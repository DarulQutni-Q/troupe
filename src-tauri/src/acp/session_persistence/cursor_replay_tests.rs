//! `replay_after` with a cursor reads the logs backward to the cursor: the
//! same records as a full read, failing closed on a corrupt line it visits.

use super::cursor_replay::{load_jsonl_after, replay_reads};
use super::*;
use serde_json::json;
use std::io::Write;

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "termul-cursor-replay-{label}-{}-{}",
        std::process::id(),
        now_millis()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn record(session_id: &str, seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        seq,
        type_: type_.to_string(),
        recorded_at: 1_000 + seq,
        payload,
    }
}

/// A session of `count` records alternating between the message and the
/// tool log, every record a few hundred bytes or more so the log dwarfs the
/// backward reader's first 16 KiB block per file.
async fn session(label: &str, count: u64) -> (PathBuf, Arc<SessionPersistence>, String) {
    let root = temp_dir(label);
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
    let session_id = format!("cursor-replay-{label}-{}", now_millis());
    persistence
        .register_session(SessionRegistration {
            session_id: session_id.clone(),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    for seq in 1..=count {
        let record = if seq % 3 == 0 {
            record(
                &session_id,
                seq,
                "tool_call",
                json!({"toolCallId": format!("t{seq}"), "title": "x".repeat(2_000)}),
            )
        } else {
            record(
                &session_id,
                seq,
                "message_chunk",
                json!({"role": "agent", "content": {"type": "text", "text": format!("m{seq} {}", "y".repeat(500))}}),
            )
        };
        persistence.enqueue_event(record).unwrap();
    }
    persistence.flush_session(&session_id).await.unwrap();
    (root, persistence, session_id)
}

fn log_path(persistence: &SessionPersistence, session_id: &str, file: &str) -> PathBuf {
    let metadata = persistence.metadata(session_id).unwrap();
    persistence
        .session_dir(&metadata.storage_key)
        .unwrap()
        .join(file)
}

#[tokio::test]
async fn cursor_read_returns_exactly_the_records_after_the_cursor() {
    let (root, persistence, sid) = session("exact", 300).await;
    let full = persistence.replay_after(&sid, 0).unwrap();
    assert_eq!(full.len(), 300);

    for cursor in [1u64, 2, 3, 150, 297, 299, 300] {
        let tail = persistence.replay_after(&sid, cursor).unwrap();
        let expected: Vec<u64> = full
            .iter()
            .map(|record| record.seq)
            .filter(|seq| *seq > cursor)
            .collect();
        assert_eq!(
            tail.iter().map(|record| record.seq).collect::<Vec<_>>(),
            expected,
            "cursor {cursor}"
        );
        // Same records, not just the same seqs.
        let start = usize::try_from(cursor).unwrap();
        assert_eq!(tail.as_slice(), &full[start..]);
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cursor_read_cost_follows_the_replay_not_the_log() {
    let (root, persistence, sid) = session("cost", 600).await;
    let total: u64 = [MESSAGES_FILE, TOOL_CALLS_FILE]
        .iter()
        .map(|file| fs::metadata(log_path(&persistence, &sid, file)).unwrap().len())
        .sum();
    let before = replay_reads(&sid);

    let tail = persistence.replay_after(&sid, 590).unwrap();

    assert_eq!(tail.len(), 10);
    let read = replay_reads(&sid).bytes - before.bytes;
    assert!(read < total / 4, "a 10-record catch-up read {read} of {total} bytes");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cursor_beyond_the_log_is_a_stale_cursor() {
    let (root, persistence, sid) = session("stale", 5).await;
    assert!(matches!(
        persistence.replay_after(&sid, 6),
        Err(SessionPersistenceError::StaleCursor { cursor: 6, last_seq: 5 })
    ));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_corrupt_line_inside_the_replayed_tail_fails_closed() {
    let dir = temp_dir("corrupt-tail");
    let path = dir.join("log.jsonl");
    let mut file = fs::File::create(&path).unwrap();
    for seq in 1..=3u64 {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    writeln!(file, "{{not json").unwrap();
    for seq in 4..=5u64 {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    drop(file);

    assert!(matches!(
        load_jsonl_after(&path, "s", 2),
        Err(SessionPersistenceError::CorruptSession)
    ));
    // A foreign session's record is corrupt too, like `load_jsonl`.
    assert!(matches!(
        load_jsonl_after(&path, "other", 4),
        Err(SessionPersistenceError::CorruptSession)
    ));
    // The read stops at seq 4, before the bad line, so the tail is readable.
    let tail = load_jsonl_after(&path, "s", 4).unwrap();
    assert_eq!(tail.iter().map(|record| record.seq).collect::<Vec<_>>(), [5]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_log_is_an_error_like_the_full_read() {
    let dir = temp_dir("missing");
    let path = dir.join("absent.jsonl");
    assert!(load_jsonl_after(&path, "s", 1).is_err());
    assert!(load_jsonl(&path, "s", false).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_out_of_order_log_falls_back_to_the_full_read() {
    let dir = temp_dir("unordered");
    let path = dir.join("log.jsonl");
    let mut file = fs::File::create(&path).unwrap();
    // Seq 10 sits before seq 3: a backward read stopping at 3 for cursor 4
    // would miss it.
    for seq in [1u64, 2, 10, 3, 11] {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    drop(file);

    let read = load_jsonl_after(&path, "s", 4).unwrap();
    let mut seqs: Vec<u64> = read
        .iter()
        .map(|record| record.seq)
        .filter(|seq| *seq > 4)
        .collect();
    seqs.sort_unstable();
    assert_eq!(seqs, [10, 11]);

    let dup = dir.join("dup.jsonl");
    let mut file = fs::File::create(&dup).unwrap();
    for seq in [1u64, 5, 6, 6] {
        let line = serde_json::to_string(&record("s", seq, "message_chunk", json!({}))).unwrap();
        writeln!(file, "{line}").unwrap();
    }
    drop(file);
    // The full read hands the duplicate to `validate_and_sort`, which fails
    // it closed (and `replay_after`'s seq-intruder salvage takes over).
    let mut read = load_jsonl_after(&dup, "s", 4).unwrap();
    assert_eq!(read.len(), 4);
    assert!(validate_and_sort(&mut read).is_err());
    fs::remove_dir_all(dir).unwrap();
}

/// Timing evidence for the relay reconnect loop: a ~100 MB session of
/// ~230k records (the live host's shape: tool log ~80% of the bytes), then
/// 13- and 267-event cursor catch-ups through `replay_after`. Run with
/// `cargo test --lib cursor_replay_bench -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark: writes ~100 MB to the temp dir"]
fn cursor_replay_bench() {
    const COUNT: u64 = 230_000;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let root = temp_dir("bench");
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let (persistence, sid) = rt.block_on(async {
        let persistence = SessionPersistence::open(root.join("store")).await.unwrap();
        let sid = format!("cursor-replay-bench-{}", now_millis());
        persistence
            .register_session(SessionRegistration {
                session_id: sid.clone(),
                cwd: cwd.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        (persistence, sid)
    });
    // Write the two logs directly (the writer would take minutes), then
    // point the metadata frontier at the last seq.
    let messages = log_path(&persistence, &sid, MESSAGES_FILE);
    let tools = log_path(&persistence, &sid, TOOL_CALLS_FILE);
    let mut messages_out = std::io::BufWriter::new(fs::File::create(&messages).unwrap());
    let mut tools_out = std::io::BufWriter::new(fs::File::create(&tools).unwrap());
    for seq in 1..=COUNT {
        if seq % 5 == 0 {
            let line = serde_json::to_string(&record(
                &sid,
                seq,
                "message_chunk",
                json!({"role": "agent", "content": {"type": "text", "text": format!("m{seq} {}", "y".repeat(300))}}),
            ))
            .unwrap();
            writeln!(messages_out, "{line}").unwrap();
        } else {
            let line = serde_json::to_string(&record(
                &sid,
                seq,
                "tool_call_update",
                json!({"toolCallId": format!("t{seq}"), "content": "x".repeat(420)}),
            ))
            .unwrap();
            writeln!(tools_out, "{line}").unwrap();
        }
    }
    drop(messages_out);
    drop(tools_out);
    // Reopen: `recover()` lifts `last_seq` to the logs' tail seq.
    drop(persistence);
    let persistence = rt.block_on(SessionPersistence::open(root.join("store"))).unwrap();
    assert_eq!(persistence.last_seq(&sid).unwrap(), COUNT);
    let total = fs::metadata(&messages).unwrap().len() + fs::metadata(&tools).unwrap().len();
    eprintln!("[bench] session: {COUNT} records, {total} bytes on disk");

    for (label, cursor) in [
        ("13-event", COUNT - 13),
        ("267-event", COUNT - 267),
        ("full (cursor 0)", 0),
    ] {
        let before = replay_reads(&sid);
        let started = std::time::Instant::now();
        let records = persistence.replay_after(&sid, cursor).unwrap();
        let elapsed = started.elapsed();
        let read = replay_reads(&sid).bytes - before.bytes;
        eprintln!(
            "[bench] {label}: replayed {} records in {} ms, {read} bytes read",
            records.len(),
            elapsed.as_millis()
        );
    }
    fs::remove_dir_all(root).unwrap();
}
