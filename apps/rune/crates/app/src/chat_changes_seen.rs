//! What this device has seen of each chat's changed files (`stores/changes-seen-store.ts`,
//! `termul.changes-seen` in React's localStorage): a record kept per device on the host's
//! store under `changes-seen`, so the blue dot on a chat's Changes segment stays off for files
//! already looked at after a restart. At most [`MAX_SEEN_SESSIONS`] chats are kept; the one
//! seen longest ago drops first.

use std::collections::BTreeMap;

use client::link::Status;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::sync::{CLOSED, Pending};

/// This device's key for the record (`CHANGES_SEEN_STORAGE_KEY`).
pub(crate) const SEEN_KEY: &str = "changes-seen";

/// `MAX_SEEN_SESSIONS`.
pub const MAX_SEEN_SESSIONS: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Read {
    #[default]
    Unasked,
    Asked,
    /// Read, or unreadable: a mark may be written.
    Settled,
}

/// The record: chat id to the fingerprint last looked at, and the chats oldest first.
#[derive(Debug, Default)]
pub struct Seen {
    map: BTreeMap<String, String>,
    order: Vec<String>,
    read: Read,
}

impl Seen {
    #[must_use]
    pub fn get(&self, session: &str) -> Option<&str> {
        self.map.get(session).map(String::as_str)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// `markSeen`: moves `session` to the newest place and drops the oldest past the cap.
    /// False when nothing changed.
    pub fn mark(&mut self, session: &str, fingerprint: &str) -> bool {
        if self.get(session) == Some(fingerprint) && self.order.last().map(String::as_str) == Some(session) {
            return false;
        }
        self.order.retain(|id| id != session);
        self.order.push(session.to_owned());
        self.map.insert(session.to_owned(), fingerprint.to_owned());
        self.trim();
        true
    }

    fn trim(&mut self) {
        let extra = self.order.len().saturating_sub(MAX_SEEN_SESSIONS);
        for dropped in self.order.drain(..extra) {
            self.map.remove(&dropped);
        }
    }

    /// The stored record's `partialize`: `{ seen, order }`.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({ "seen": self.map, "order": self.order })
    }

    /// Folds a stored record in under what this run marked already: a chat marked here
    /// keeps its fresher fingerprint and place, the stored ones go before it. A record that
    /// is not `{ seen, order }` of text is ignored; ids missing from `order` come after the
    /// ordered ones, by id.
    pub fn load(&mut self, stored: &Value) {
        let Some(seen) = stored.get("seen").and_then(Value::as_object) else { return };
        let mut order: Vec<String> = stored
            .get("order")
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        order.retain(|id| seen.get(id).is_some_and(Value::is_string));
        let mut seen_ids: Vec<&String> = seen.keys().filter(|id| !order.contains(id)).collect();
        seen_ids.sort();
        order.extend(seen_ids.into_iter().filter(|id| seen[id.as_str()].is_string()).cloned());
        let mut merged = BTreeMap::new();
        let mut merged_order = Vec::new();
        for id in order {
            if !self.map.contains_key(&id) && !merged.contains_key(&id) {
                merged.insert(id.clone(), seen[id.as_str()].as_str().unwrap_or_default().to_owned());
                merged_order.push(id);
            }
        }
        merged_order.append(&mut self.order);
        merged.append(&mut self.map);
        self.map = merged;
        self.order = merged_order;
        self.trim();
    }
}

impl State {
    /// Asks for the saved record once, while the link is up.
    pub(crate) fn read_changes_seen(&mut self) {
        let down = matches!(self.session.status, Status::Reconnecting { .. } | Status::Halted { .. } | Status::Stopped);
        if down || self.session.chat.changes.seen.read != Read::Unasked {
            return;
        }
        self.session.chat.changes.seen.read = Read::Asked;
        let key = self.device_key(SEEN_KEY);
        self.call(WsRequestType::StoreRead, json!({ "key": key }), Pending::ReadChangesSeen);
    }

    pub(crate) fn changes_seen_loaded(&mut self, saved: Option<Value>) {
        let seen = &mut self.session.chat.changes.seen;
        if seen.read != Read::Asked {
            return;
        }
        seen.read = Read::Settled;
        let marked = !seen.is_empty();
        match &saved {
            Some(value) => seen.load(value),
            None => {}
        }
        log::info!("[changes-seen] {} chats read", seen.len());
        // Marks made before the read landed are written over what it held.
        if marked {
            self.write_changes_seen();
        }
    }

    /// A lost read is asked again on the next link; any other failure starts empty.
    pub(crate) fn changes_seen_unread(&mut self, code: &str) {
        log::warn!("[changes-seen] reading the record failed: {code}");
        let seen = &mut self.session.chat.changes.seen;
        if seen.read == Read::Asked {
            seen.read = if code == CLOSED { Read::Unasked } else { Read::Settled };
        }
    }

    /// `markSeen` for `session`: kept in memory at once, written once the saved record has
    /// been read (a write before would replace it).
    pub(crate) fn mark_seen_files(&mut self, session: &str, fingerprint: &str) {
        if !self.session.chat.changes.seen.mark(session, fingerprint) {
            return;
        }
        if self.session.chat.changes.seen.read == Read::Settled {
            self.write_changes_seen();
        }
    }

    fn write_changes_seen(&mut self) {
        let value = self.session.chat.changes.seen.to_value();
        self.write(SEEN_KEY, value, Pending::Write(SEEN_KEY.to_owned()));
    }
}
