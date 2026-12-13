use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::chat_changes_seen::{MAX_SEEN_SESSIONS, SEEN_KEY, Seen};
use crate::tests::{connected, read_reply};

/// The `changes-seen` store calls sent so far: call id, kind and payload.
fn calls(s: &State) -> Vec<(u64, WsRequestType, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { call, kind, payload, .. } if payload["key"].as_str().is_some_and(|k| k.ends_with(&format!("/{SEEN_KEY}"))) => Some((*call, *kind, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_mark_moves_its_chat_to_the_newest_place() {
    let mut seen = Seen::default();
    assert!(seen.mark("a", "1"));
    assert!(seen.mark("b", "1"));
    assert!(!seen.mark("b", "1"), "the same fingerprint on the newest chat changes nothing");
    assert!(seen.mark("a", "1"), "the same fingerprint on an older chat moves it up");
    assert_eq!(seen.to_value()["order"], json!(["b", "a"]));
    assert!(seen.mark("a", "2"));
    assert_eq!(seen.get("a"), Some("2"));
}

#[test]
fn the_seen_record_keeps_the_newest_200_chats() {
    let mut seen = Seen::default();
    for i in 0..MAX_SEEN_SESSIONS + 5 {
        seen.mark(&format!("chat-{i}"), "f");
    }
    assert_eq!(seen.len(), MAX_SEEN_SESSIONS);
    assert_eq!(seen.get("chat-0"), None, "the chat seen longest ago dropped first");
    assert_eq!(seen.get("chat-4"), None);
    assert_eq!(seen.get("chat-5"), Some("f"));
    assert_eq!(seen.to_value()["seen"].as_object().map(|m| m.len()), Some(MAX_SEEN_SESSIONS));
    seen.mark("chat-5", "g");
    seen.mark("fresh", "f");
    assert_eq!(seen.get("chat-6"), None, "a re-marked chat is kept, the next oldest goes");
    assert_eq!(seen.get("chat-5"), Some("g"));
}

#[test]
fn a_stored_record_loads_in_its_order_under_this_runs_marks() {
    let mut seen = Seen::default();
    seen.mark("c", "new");
    seen.load(&json!({ "seen": { "a": "1", "b": "2", "c": "old", "d": "4" }, "order": ["b", "a", "c"] }));
    assert_eq!(seen.get("c"), Some("new"), "this run's mark is fresher");
    assert_eq!(seen.get("d"), Some("4"), "an id missing from the order is kept");
    assert_eq!(seen.to_value()["order"], json!(["b", "a", "d", "c"]));
}

#[test]
fn an_unreadable_stored_record_is_ignored() {
    for bad in [json!(null), json!("x"), json!({ "seen": 4 }), json!({ "order": ["a"] })] {
        let mut seen = Seen::default();
        seen.mark("a", "1");
        seen.load(&bad);
        assert_eq!(seen.to_value(), json!({ "seen": { "a": "1" }, "order": ["a"] }), "{bad}");
    }
    let mut seen = Seen::default();
    seen.load(&json!({ "seen": { "a": 1, "b": "2" }, "order": ["a", "b", 7] }));
    assert_eq!(seen.to_value(), json!({ "seen": { "b": "2" }, "order": ["b"] }), "a non-text fingerprint is dropped");
}

#[test]
fn the_saved_record_is_read_once_and_restores_the_dots() {
    let mut s = connected();
    s.read_changes_seen();
    s.read_changes_seen();
    let sent = calls(&s);
    assert_eq!(sent.len(), 1, "one read");
    assert_eq!(sent[0].1, WsRequestType::StoreRead);
    s.apply(read_reply(sent[0].0, json!({ "_version": 1, "data": { "seen": { "chat-1": "fp" }, "order": ["chat-1"] } })));
    assert_eq!(s.session.chat.changes.seen.get("chat-1"), Some("fp"));
    s.read_changes_seen();
    assert_eq!(calls(&s).len(), 1, "never read again");
}

#[test]
fn a_mark_is_written_with_the_whole_record_once_the_read_landed() {
    let mut s = connected();
    s.read_changes_seen();
    let (call, _, _) = calls(&s)[0].clone();
    s.mark_seen_files("chat-2", "fp2");
    assert_eq!(calls(&s).len(), 1, "no write before the saved record is read: it would replace it");
    s.apply(read_reply(call, json!({ "_version": 1, "data": { "seen": { "chat-1": "fp" }, "order": ["chat-1"] } })));
    let writes: Vec<_> = calls(&s).into_iter().filter(|(_, kind, _)| *kind == WsRequestType::StoreWrite).collect();
    assert_eq!(writes.len(), 1, "the early mark is written once the read lands");
    assert_eq!(writes[0].2["value"]["data"], json!({ "seen": { "chat-1": "fp", "chat-2": "fp2" }, "order": ["chat-1", "chat-2"] }));
    s.mark_seen_files("chat-2", "fp2");
    assert_eq!(calls(&s).len(), 2, "an unchanged mark writes nothing");
    s.mark_seen_files("chat-3", "fp3");
    assert_eq!(calls(&s).len(), 3);
}

#[test]
fn a_read_lost_to_a_closed_link_is_asked_again_and_other_failures_start_empty() {
    let mut s = connected();
    s.read_changes_seen();
    s.changes_seen_unread("closed");
    s.read_changes_seen();
    assert_eq!(calls(&s).len(), 2, "asked again after the link dropped");
    s.changes_seen_unread("boom");
    s.read_changes_seen();
    assert_eq!(calls(&s).len(), 2, "settled: not asked again");
    s.mark_seen_files("chat-1", "fp");
    assert_eq!(calls(&s).len(), 3, "a mark is written once the read is given up");
}
