//! A shared key written before it was read (`settings/app`, `settings/keyboard-shortcuts`).
//!
//! A write needs the revision this client read, so the host can tell it from a blind overwrite
//! of what another device saved. When the boot read failed (or has not answered), the user's
//! change cannot be sent yet. It is held here, the latest value per key, with the toast the
//! React client shows for a refused write (`use-persistence-error-toasts.ts`, `STORE_BASE_REQUIRED`
//! and `STORE_NOT_HYDRATED`), and the read is asked for again. When a read lands, the held value
//! goes out over its fresh revision, merged by this rule: the host's record stands except for
//! the fields the user changed, a field being changed when the held value differs from the
//! defaults the client showed while the key was unread. A write is never sent without a base
//! revision, so the guard that keeps one device from overwriting another stays whole.

use serde_json::{Map, Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::sync::{CLOSED, Pending, Shared};

/// The newest value the user wrote to a key this client has not read, and what the client
/// showed for that key before the write (the defaults).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Unread {
    latest: Value,
    baseline: Value,
}

/// The `settings/…` stored values' name in the toast (`KEY_LABELS` in
/// `use-persistence-error-toasts.ts`).
const LABEL: &str = "the settings";

impl State {
    /// The record a key shows while it is unread, when a write to it may be held until the
    /// read lands. Keys with their own unread handling (the pinned commands queue their toggles,
    /// the agent configs refuse the save on their own screens) return `None`.
    fn unread_baseline(&self, shared: Shared) -> Option<Value> {
        match shared {
            Shared::AppSettings => Some(Value::Object(model::settings::defaults())),
            Shared::Shortcuts => serde_json::to_value(model::shortcuts::defaults(self.shortcuts.platform)).ok(),
            Shared::PinnedCommands | Shared::AcpAgents | Shared::AcpAuthMethods => None,
        }
    }

    /// Whether a read of the key is on the wire.
    fn shared_read_in_flight(&self, shared: Shared) -> bool {
        self.session.sync.pending.values().any(|p| matches!(p, Pending::ReadShared(s) if *s == shared))
    }

    fn request_shared_read(&mut self, shared: Shared) {
        self.call(WsRequestType::StoreRead, json!({ "key": shared.host_key() }), Pending::ReadShared(shared));
    }

    /// A write to a key this client never read: it is held (the newest value only), the user
    /// is told, and the read is asked for again unless one is already coming.
    pub(crate) fn write_unread_shared(&mut self, shared: Shared, data: Value) {
        let Some(baseline) = self.unread_baseline(shared).filter(|_| data.is_object()) else {
            log::warn!("[app] not writing {}: it was never read", shared.host_key());
            return;
        };
        let first = !self.session.sync.unread.contains_key(&shared);
        let key = shared.host_key();
        match self.session.sync.unread.get_mut(&shared) {
            Some(held) => held.latest = data,
            None => {
                self.session.sync.unread.insert(shared, Unread { latest: data, baseline });
            }
        }
        let coming = self.shared_read_in_flight(shared);
        log::warn!("[app] holding the write to {key}: it was never read (read in flight: {coming})");
        if !coming {
            self.request_shared_read(shared);
        }
        if first && !coming {
            self.toast_error(
                &format!("Could not save {LABEL}"),
                "This page has not loaded its stored value yet. Retrying.",
            );
        }
    }

    /// A read of a shared key landed: the value goes to its screen, with the user's held
    /// changes laid over it, and the held write goes out over the revision just read.
    pub(crate) fn shared_read_settled(&mut self, shared: Shared, fresh: Option<Value>) {
        let Some(held) = self.session.sync.unread.remove(&shared) else {
            return self.shared_loaded(shared, fresh);
        };
        let merged = merge_held(fresh.as_ref(), &held);
        log::info!("[app] applying the held write to {} over the stored value", shared.host_key());
        let changed = fresh.as_ref() != Some(&merged);
        self.shared_loaded(shared, Some(merged.clone()));
        if changed {
            self.write_shared(shared, merged);
        }
    }

    /// A read of a shared key failed. A held write stays held; the next write to the key (or
    /// the next link) reads again, so a host that is down is not asked in a loop.
    pub(crate) fn shared_read_failed(&mut self, shared: Shared, code: &str) {
        if !self.session.sync.unread.contains_key(&shared) || code == CLOSED {
            return;
        }
        self.toast_error(
            &format!("Could not save {LABEL}"),
            &format!("Their stored value could not be read ({code}). The change is kept and saved once it loads."),
        );
    }
}

/// The stored record (`fresh`, or the unread baseline when the key is absent) with every field
/// the user changed replaced by the held value, and every field the user removed dropped.
fn merge_held(fresh: Option<&Value>, held: &Unread) -> Value {
    let (Some(latest), Some(baseline)) = (held.latest.as_object(), held.baseline.as_object()) else {
        return held.latest.clone();
    };
    let mut out: Map<String, Value> = match fresh.or(Some(&held.baseline)) {
        Some(Value::Object(map)) => map.clone(),
        _ => baseline.clone(),
    };
    for (field, value) in latest {
        if baseline.get(field) != Some(value) {
            out.insert(field.clone(), value.clone());
        }
    }
    for field in baseline.keys() {
        if !latest.contains_key(field) {
            out.remove(field);
        }
    }
    Value::Object(out)
}

#[cfg(test)]
#[path = "sync_unread_tests.rs"]
mod tests;
