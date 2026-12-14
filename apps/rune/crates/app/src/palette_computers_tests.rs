use client::link::Status;
use model::remote_cache::{LOCAL_HOST_ID, OfflineCachedChat};
use serde_json::json;

use super::KEY;
use crate::State;
use crate::tests::{loaded, runtime_with};

fn chat(id: &str, project: Option<&str>, title: &str, extra: serde_json::Value) -> model::chats::Chat {
    let mut c = json!({ "sessionId": id, "projectId": project, "title": title, "lastActivityAt": 1.0, "createdAt": 1.0 });
    c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    serde_json::from_value(c).unwrap()
}

fn saved(id: &str, title: &str) -> OfflineCachedChat {
    OfflineCachedChat { chat_id: id.into(), title: title.into(), updated_at: Some(1), preview: String::new(), messages: Vec::new() }
}

/// This computer shown, `host-b` reachable with three chats, `host-c` offline with two saved.
fn three_computers(query: &str) -> State {
    let mut s = loaded();
    s.host_switcher.active_host_id = LOCAL_HOST_ID.to_owned();
    s.waker = Some(std::sync::Arc::new(|| {}));
    let mut b = loaded();
    b.host_switcher.active_host_id = "host-b".into();
    b.session.chats.replace(vec![
        chat("b-1", Some("p-b"), "Login on b", json!({})),
        chat("b-q", None, "Login notes on b", json!({ "kind": "quick" })),
        chat("b-found", Some("p-b"), "Login found on disk", json!({ "discovered": true })),
    ]);
    s.fleet.parked.insert("host-b".into(), Box::new(b));
    let mut c = loaded();
    c.host_switcher.active_host_id = "host-c".into();
    c.session.status = Status::HostOffline;
    s.fleet.parked.insert("host-c".into(), Box::new(c));
    s.offline_chats.upsert("host-c", saved("c-1", "Login saved on c"));
    s.offline_chats.upsert("host-c", saved("c-2", "Groceries"));
    s.palette.query = rune::TextEdit::new(query);
    s
}

fn other_computers(s: &State) -> Vec<(String, Option<String>)> {
    super::shown(s)
        .into_iter()
        .filter(|(heading, _)| heading.label() == "On other computers")
        .map(|(_, row)| (row.id, row.description))
        .collect()
}

#[test]
fn a_query_finds_chats_on_the_other_computers_by_computer() {
    let found = other_computers(&three_computers("login"));

    let ids: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids.len(), 3, "{found:?}");
    assert!(ids[..2].contains(&"host-chat:host-b|b-1") && ids[..2].contains(&"host-chat:host-b|b-q"), "host-b first, by name");
    assert_eq!(ids[2], "saved-chat:host-c|c-1", "an offline computer answers from saved chats");
    let meta = |id: &str| found.iter().find(|(i, _)| i == id).and_then(|(_, d)| d.clone());
    assert_eq!(meta("host-chat:host-b|b-1").as_deref(), Some("host-b · beta"));
    assert_eq!(meta("host-chat:host-b|b-q").as_deref(), Some("host-b · Quick chat"));
    assert_eq!(meta("saved-chat:host-c|c-1").as_deref(), Some("host-c · Saved, read only"));
}

#[test]
fn no_query_lists_no_other_computers_chats() {
    assert!(other_computers(&three_computers("")).is_empty());
    assert!(other_computers(&three_computers("   ")).is_empty());
}

#[test]
fn the_other_computers_group_is_capped() {
    let mut s = three_computers("login");
    let many = (0..20).map(|i| chat(&format!("m-{i}"), Some("p-a"), &format!("Login {i}"), json!({}))).collect();
    s.fleet.parked.get_mut("host-b").unwrap().session.chats.replace(many);

    assert_eq!(other_computers(&s).len(), super::OTHER_COMPUTERS_LIMIT);
}

#[test]
fn picking_another_computers_chat_shows_that_computer_with_it_open() {
    let mut rt = runtime_with(three_computers(""), (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.overlays.open(KEY);
        s.run_command("host-chat:host-b|b-1");
        true
    });
    rt.frame(0.1);

    assert!(!rt.state.overlays.is_open(KEY));
    assert_eq!(rt.state.host_switcher.active_host_id, "host-b");
    assert!(rt.state.fleet.parked.contains_key(LOCAL_HOST_ID));
    let tabs: Vec<String> = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter())
        .filter_map(|tab| match tab {
            model::workspace::Tab::AgentChat { session_id, .. } => Some(session_id.clone()),
            _ => None,
        })
        .collect();
    let deferred = rt.state.session.chat.open_when_shown.as_ref().map(|(_, session)| session.clone());
    assert!(tabs.contains(&"b-1".to_owned()) || deferred.as_deref() == Some("b-1"), "{tabs:?} {deferred:?}");
}

#[test]
fn picking_a_saved_chat_opens_it_read_only_on_this_computer() {
    let mut rt = runtime_with(three_computers(""), (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.overlays.open(KEY);
        s.run_command("saved-chat:host-c|c-1");
        true
    });
    rt.frame(0.1);

    assert!(!rt.state.overlays.is_open(KEY));
    assert!(rt.state.overlays.is_open(crate::saved_chat_view::KEY));
    assert_eq!(rt.state.fleet.reading.as_ref().map(|r| r.chat.chat_id.as_str()), Some("c-1"));
    assert_eq!(rt.state.host_switcher.active_host_id, LOCAL_HOST_ID);
}
