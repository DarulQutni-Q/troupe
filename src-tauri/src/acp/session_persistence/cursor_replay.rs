//! Cursor replay that reads only the part of a log a reconnect is missing.
//!
//! A reconnecting client resubscribes with the last seq it holds. The full
//! read ([`load_jsonl`]) costs the whole file: about 5-7 s for a 100 MB
//! session, even when only a dozen events are missing, which pushes a relay
//! reconnect past the client's resubscribe timeout. [`load_jsonl_after`]
//! reads the log from its end backward and stops at the first record at or
//! below the cursor, so the cost follows the replayed tail, not the file.

use std::ops::ControlFlow;

use super::*;

/// The records of the JSONL log at `path` with `seq > cursor`, in file order.
///
/// Sound because the session writer appends with strictly increasing seqs
/// across both logs (`append_record_then` refuses a seq at or below the
/// session's `last_seq`), so every line before the first one at or below
/// the cursor is older too. Fails closed like [`load_jsonl`] without torn
/// tail repair: a visited line that is not a record of `session_id` is
/// `CorruptSession`, which the caller's seq-intruder salvage handles. Lines
/// before the stop line are not read, so a corrupt line there goes unnoticed
/// here; the full reads still catch it.
///
/// A visited record whose seq is not below the one after it means the log
/// is out of seq order (the tail scan treats that as possible for old tool
/// logs), so the stop line proves nothing: the whole file is read instead.
pub(super) fn load_jsonl_after(
    path: &Path,
    session_id: &str,
    cursor: u64,
) -> Result<Vec<PersistedEventRecord>> {
    let mut file = fs::File::open(path)?;
    let end = file.metadata()?.len();
    let mut records = Vec::new();
    let mut corrupt = false;
    let mut unordered = false;
    let mut later_seq = u64::MAX;
    let bytes_read = scan_lines_backward(&mut file, end, 0, |line, _terminated| {
        // The envelope probe skips the payload, so the stop line (often one
        // large tool output) is never materialized.
        let Some(probe) = probe_record(line, session_id) else {
            corrupt = true;
            return ControlFlow::Break(());
        };
        if probe.seq == 0 || probe.seq >= later_seq {
            unordered = true;
            return ControlFlow::Break(());
        }
        later_seq = probe.seq;
        if probe.seq <= cursor {
            return ControlFlow::Break(());
        }
        match serde_json::from_slice::<PersistedEventRecord>(line) {
            Ok(record)
                if record.schema_version == SESSION_SCHEMA_VERSION
                    && record.session_id == session_id =>
            {
                records.push(record);
                ControlFlow::Continue(())
            }
            _ => {
                corrupt = true;
                ControlFlow::Break(())
            }
        }
    })?;
    crate::heap_trim::note_read(usize::try_from(bytes_read).unwrap_or(usize::MAX));
    note_replay_read(session_id, bytes_read);
    if corrupt {
        return Err(SessionPersistenceError::CorruptSession);
    }
    if unordered {
        log::info!(
            "[acp-history] replay_after session_id={} cursor={cursor} source=full \
             (log out of seq order)",
            crate::logging::redact_session_id(session_id)
        );
        let records = load_jsonl(path, session_id, false)?;
        note_replay_read(session_id, fs::metadata(path).map_or(0, |meta| meta.len()));
        return Ok(records);
    }
    records.reverse();
    super::tail_scan::note_full_parses(session_id, records.len());
    Ok(records)
}

/// Test-only tally of durable cursor-replay reads per session: how many
/// times `replay_after` read the logs and how many bytes it read, so tests
/// can prove a subscribe served from the ring never touched the disk and a
/// tail read stays proportional to the replay.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ReplayReads {
    pub(crate) reads: usize,
    pub(crate) bytes: u64,
}

#[cfg(test)]
static REPLAY_READS: std::sync::LazyLock<parking_lot::Mutex<HashMap<String, ReplayReads>>> =
    std::sync::LazyLock::new(Default::default);

#[cfg(test)]
pub(super) fn note_replay_read(session_id: &str, bytes: u64) {
    let mut reads = REPLAY_READS.lock();
    let entry = reads.entry(session_id.to_string()).or_default();
    entry.reads += 1;
    entry.bytes += bytes;
}

#[cfg(not(test))]
#[inline]
pub(super) fn note_replay_read(_session_id: &str, _bytes: u64) {}

/// What `replay_after` has read for `session_id` so far (test only).
#[cfg(test)]
pub(crate) fn replay_reads(session_id: &str) -> ReplayReads {
    REPLAY_READS.lock().get(session_id).copied().unwrap_or_default()
}
