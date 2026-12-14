use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::{Unread, merge_held};
use crate::State;
use crate::sync::Shared;
use crate::tests::connected;

const SETTINGS: &str = "shared/lww/settings/app";
const SHORTCUTS: &str = "shared/lww/settings/keyboard-shortcuts";

/// The call numbers of the reads of `key`, oldest first.
fn reads(s: &State, key: &str) -> Vec<u64> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == key => Some(*call),
            _ => None,
        })
        .collect()
}

/// The `(baseRevision, data)` of each write of `key`, oldest first.
fn writes(s: &State, key: &str) -> Vec<(Value, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. } if payload["key"] == key => {
                Some((payload["baseRevision"].clone(), payload["value"]["data"].clone()))
            }
            _ => None,
        })
        .collect()
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn fail(s: &mut State, call: u64, code: &str) {
    s.apply(Output::Reply { call, result: Err(WsError { code: code.into(), message: "store down".into(), details: None }) });
}

fn answer(s: &mut State, call: u64, revision: u64, data: Value) {
    let value = model::persistence::stored(data);
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "value": value, "revision": revision }))) });
}

/// A state whose boot read of `settings/app` (call 4) failed.
fn unread_settings() -> State {
    let mut s = connected();
    assert_eq!(reads(&s, SETTINGS), [4]);
    fail(&mut s, 4, "internal");
    assert!(!s.shared_read(Shared::AppSettings));
    s
}

/// The host's record: the defaults with another device's theme.
fn hosts_record() -> Value {
    let mut record = model::settings::defaults();
    record.insert("colorTheme".into(), json!("nord"));
    Value::Object(record)
}

#[test]
fn a_write_to_an_unread_key_is_held_with_a_toast_and_a_new_read() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    assert!(writes(&s, SETTINGS).is_empty(), "never written without a base revision");
    assert_eq!(toasts(&s), ["Could not save the settings"]);
    assert_eq!(reads(&s, SETTINGS).len(), 2, "the read is asked for again");
    assert_eq!(s.session.sync.unread[&Shared::AppSettings].latest["terminalFontSize"], json!(17));
}

#[test]
fn the_read_landing_writes_the_held_value_over_the_fresh_revision() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    answer(&mut s, call, 7, hosts_record());
    let sent = writes(&s, SETTINGS);
    let (base, data) = sent.last().expect("the held write goes out");
    assert_eq!(base, &json!(7), "over the revision just read");
    assert_eq!(data["terminalFontSize"], json!(17), "the user's change");
    assert_eq!(data["colorTheme"], json!("nord"), "the host's value for a field the user did not touch");
    assert_eq!(s.settings.get("colorTheme"), &json!("nord"));
    assert_eq!(s.settings.get("terminalFontSize"), &json!(17));
    assert!(s.session.sync.unread.is_empty());
}

#[test]
fn repeated_writes_keep_the_latest_one_read_and_one_toast() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(15));
    s.set_setting("terminalFontSize", json!(16));
    s.set_setting("terminalFontSize", json!(18));
    assert_eq!(reads(&s, SETTINGS).len(), 2, "one read while it is on the wire");
    assert_eq!(toasts(&s).len(), 1);
    let call = reads(&s, SETTINGS)[1];
    answer(&mut s, call, 7, hosts_record());
    let sent = writes(&s, SETTINGS);
    assert_eq!(sent.len(), 1, "only the newest value is written");
    assert_eq!(sent[0].1["terminalFontSize"], json!(18));
}

#[test]
fn a_write_while_the_boot_read_is_still_out_waits_for_it_without_a_toast() {
    let mut s = connected();
    s.set_setting("terminalFontSize", json!(17));
    assert!(writes(&s, SETTINGS).is_empty());
    assert_eq!(reads(&s, SETTINGS), [4], "the boot read is the read that is coming");
    assert!(toasts(&s).is_empty());
    assert!(s.session.sync.unread.contains_key(&Shared::AppSettings));
    answer(&mut s, 4, 5, hosts_record());
    let sent = writes(&s, SETTINGS);
    let (base, data) = sent.last().expect("written");
    assert_eq!(data["terminalFontSize"], json!(17));
    assert_eq!(base, &json!(5));
}

#[test]
fn a_failed_reread_keeps_the_value_and_the_next_write_reads_again() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    fail(&mut s, call, "internal");
    assert_eq!(toasts(&s).len(), 2, "the failed read is told too");
    assert_eq!(reads(&s, SETTINGS).len(), 2, "not asked again in a loop");
    s.set_setting("terminalFontSize", json!(19));
    assert_eq!(reads(&s, SETTINGS).len(), 3, "the next edit reads again");
    assert_eq!(toasts(&s).len(), 2, "without another toast for the same hold");
    let call = reads(&s, SETTINGS)[2];
    answer(&mut s, call, 8, hosts_record());
    assert_eq!(writes(&s, SETTINGS).last().expect("written").1["terminalFontSize"], json!(19));
}

#[test]
fn a_dropped_link_keeps_the_held_value_without_a_toast() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    let before = toasts(&s).len();
    fail(&mut s, call, crate::sync::CLOSED);
    assert_eq!(toasts(&s).len(), before);
    assert!(s.session.sync.unread.contains_key(&Shared::AppSettings));
}

#[test]
fn the_shortcuts_are_held_the_same_way() {
    let mut s = connected();
    fail(&mut s, 5, "internal");
    s.rebind("sidebarToggle", "f9".to_owned());
    assert!(writes(&s, SHORTCUTS).is_empty());
    assert_eq!(reads(&s, SHORTCUTS).len(), 2);
    let call = reads(&s, SHORTCUTS)[1];
    answer(&mut s, call, 2, json!({ "zoomIn": { "customKey": "f8" } }));
    let sent = writes(&s, SHORTCUTS);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, json!(2));
    assert_eq!(sent[0].1["sidebarToggle"]["customKey"], json!("f9"), "the user's rebind");
    assert_eq!(sent[0].1["zoomIn"]["customKey"], json!("f8"), "the host's binding for a key the user did not touch");
}

#[test]
fn the_pinned_commands_and_agent_configs_keep_their_own_unread_handling() {
    let mut s = connected();
    s.write_shared(Shared::PinnedCommands, json!(["a"]));
    s.write_shared(Shared::AcpAgents, json!([]));
    assert!(s.session.sync.unread.is_empty(), "their screens queue or refuse the edit themselves");
    assert!(toasts(&s).is_empty());
}

fn held(latest: Value, baseline: Value) -> Unread {
    Unread { latest, baseline }
}

#[test]
fn the_merge_takes_the_users_fields_and_the_hosts_for_the_rest() {
    let baseline = json!({ "a": 1, "b": 2, "c": 3 });
    let latest = json!({ "a": 1, "b": 20, "c": 3 });
    let fresh = json!({ "a": 10, "b": 2, "c": 30, "d": 4 });
    assert_eq!(merge_held(Some(&fresh), &held(latest, baseline)), json!({ "a": 10, "b": 20, "c": 30, "d": 4 }));
}

#[test]
fn the_merge_drops_a_field_the_user_removed_and_starts_from_the_baseline_when_the_key_is_absent() {
    let baseline = json!({ "a": 1, "b": 2 });
    let latest = json!({ "a": 5 });
    let fresh = json!({ "a": 1, "b": 2, "c": 3 });
    assert_eq!(merge_held(Some(&fresh), &held(latest.clone(), baseline.clone())), json!({ "a": 5, "c": 3 }));
    assert_eq!(merge_held(None, &held(latest, baseline)), json!({ "a": 5 }));
}
