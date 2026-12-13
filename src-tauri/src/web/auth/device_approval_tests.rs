use super::*;
use crate::web::auth::devices::approval_code_hash;
use crate::web::auth::registry::{Approval, DeviceRegistry};

fn device(id: &str, approval: Approval, access: Access, code: Option<&str>) -> Device {
    Device {
        id: id.into(),
        name: format!("{id} name"),
        platform: "web".into(),
        first_seen: 1,
        last_seen: 1,
        access,
        approval,
        public_spki: format!("spki-{id}"),
        credential_hash: String::new(),
        revoked: false,
        approval_code_hash: code.map(approval_code_hash),
        origin: DeviceOrigin::Connect,
        legacy_device_id: None,
    }
}

fn auth_with(devices: Vec<Device>) -> (tempfile::TempDir, std::sync::Arc<RemoteAuth>) {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices = devices;
    registry.save(dir.path()).unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.refresh().unwrap();
    (dir, auth)
}

#[test]
fn approve_by_code_approves_the_one_device_showing_it() {
    let (_dir, auth) = auth_with(vec![
        device(
            "pending",
            Approval::Pending,
            Access::FullControl,
            Some("111111"),
        ),
        device(
            "asking",
            Approval::Approved,
            Access::ViewOnly,
            Some("222222"),
        ),
    ]);
    let pending = approve_device_by_code(&auth, "111111", None).unwrap();
    assert_eq!(pending.id, "pending");
    assert_eq!(pending.approval, DeviceApproval::Approved);
    assert_eq!(
        pending.access,
        DeviceAccess::FullControl,
        "a pending device keeps the access it asked for"
    );

    let asking = approve_device_by_code(&auth, "222222", None).unwrap();
    assert_eq!(asking.id, "asking");
    assert_eq!(
        asking.access,
        DeviceAccess::FullControl,
        "a request to make changes asks for full control"
    );
    assert!(!asking.changes_requested);
}

#[test]
fn approve_by_code_refuses_a_wrong_code_without_changing_anything() {
    let (_dir, auth) = auth_with(vec![device(
        "pending",
        Approval::Pending,
        Access::FullControl,
        Some("111111"),
    )]);
    for wrong in ["999999", "11111", "abcdef", ""] {
        let refused = approve_device_by_code(&auth, wrong, None).unwrap_err();
        assert_eq!(
            refused.code, DEVICE_APPROVAL_CODE_INVALID_CODE,
            "code {wrong:?}"
        );
    }
    assert_eq!(auth.device("pending").unwrap().approval, Approval::Pending);
}

#[test]
fn approve_by_code_refuses_an_ambiguous_code_without_changing_anything() {
    let (_dir, auth) = auth_with(vec![
        device(
            "first",
            Approval::Pending,
            Access::FullControl,
            Some("424242"),
        ),
        device(
            "second",
            Approval::Approved,
            Access::ViewOnly,
            Some("424242"),
        ),
    ]);
    let refused = approve_device_by_code(&auth, "424242", None).unwrap_err();
    assert_eq!(refused.code, DEVICE_APPROVAL_CODE_AMBIGUOUS_CODE);
    assert_eq!(auth.device("first").unwrap().approval, Approval::Pending);
    assert_eq!(auth.device("second").unwrap().access, Access::ViewOnly);
}

#[test]
fn approve_by_code_ignores_settled_and_revoked_devices() {
    let mut revoked = device(
        "revoked",
        Approval::Pending,
        Access::FullControl,
        Some("424242"),
    );
    revoked.revoked = true;
    let (_dir, auth) = auth_with(vec![
        revoked,
        device(
            "settled",
            Approval::Approved,
            Access::FullControl,
            Some("424242"),
        ),
        device(
            "waiting",
            Approval::Pending,
            Access::ViewOnly,
            Some("424242"),
        ),
    ]);
    let approved = approve_device_by_code(&auth, "424242", None).unwrap();
    assert_eq!(
        approved.id, "waiting",
        "only a device waiting for the owner can match"
    );
}

#[test]
fn the_setting_changes_live_and_persists() {
    let (dir, auth) = auth_with(vec![]);
    assert!(!auth.require_approval(), "approval is opt-in");
    assert!(auth.set_require_approval(true).unwrap());
    assert!(auth.require_approval());
    assert!(DeviceRegistry::load(dir.path()).unwrap().require_approval);
    assert!(!auth.set_require_approval(false).unwrap());
    assert!(!DeviceRegistry::load(dir.path()).unwrap().require_approval);
}

#[test]
fn only_an_account_request_the_owner_never_settled_upgrades() {
    let mut registry = DeviceRegistry::default();
    let h2_request = device("h2", Approval::Approved, Access::ViewOnly, Some("111111"));
    let owner_set = device("owner-set", Approval::Approved, Access::ViewOnly, None);
    let device_asked = device(
        "asked",
        Approval::Approved,
        Access::ViewOnly,
        Some("222222"),
    );
    let pending = device(
        "pending",
        Approval::Pending,
        Access::ViewOnly,
        Some("333333"),
    );
    let mut paired = device(
        "paired",
        Approval::Approved,
        Access::ViewOnly,
        Some("444444"),
    );
    paired.origin = DeviceOrigin::Paired;
    registry.device_opened_requests = vec!["asked".into()];

    assert!(upgrades_to_full_access(
        &registry,
        &h2_request,
        &Access::FullControl
    ));
    assert!(
        !upgrades_to_full_access(&registry, &h2_request, &Access::ViewOnly),
        "the ceiling caps it"
    );
    assert!(!upgrades_to_full_access(
        &registry,
        &owner_set,
        &Access::FullControl
    ));
    assert!(!upgrades_to_full_access(
        &registry,
        &device_asked,
        &Access::FullControl
    ));
    assert!(!upgrades_to_full_access(
        &registry,
        &pending,
        &Access::FullControl
    ));
    assert!(!upgrades_to_full_access(
        &registry,
        &paired,
        &Access::FullControl
    ));
    registry.require_approval = true;
    assert!(!upgrades_to_full_access(
        &registry,
        &h2_request,
        &Access::FullControl
    ));
}

#[test]
fn a_request_the_device_opens_itself_is_marked_and_never_upgraded() {
    let (dir, auth) = auth_with(vec![device(
        "phone",
        Approval::Approved,
        Access::ViewOnly,
        None,
    )]);
    let issued = crate::web::auth::change_requests::request_device_changes(
        &auth,
        "phone",
        RemotePolicy::Unrestricted,
        Access::FullControl,
        1_700_000_000_000,
    )
    .unwrap();
    assert!(issued.fresh);
    assert_eq!(
        DeviceRegistry::load(dir.path())
            .unwrap()
            .device_opened_requests,
        vec!["phone".to_string()]
    );
    assert!(auth
        .grant_connect_full_access("phone", &Access::FullControl, RemotePolicy::Unrestricted)
        .is_none());
    assert_eq!(auth.device("phone").unwrap().access, Access::ViewOnly);
}

#[test]
fn grant_full_access_upgrades_an_h2_request_unless_policy_or_setting_says_no() {
    let (_dir, auth) = auth_with(vec![device(
        "h2",
        Approval::Approved,
        Access::ViewOnly,
        Some("111111"),
    )]);
    for policy in [RemotePolicy::ViewOnly, RemotePolicy::Off] {
        assert!(auth
            .grant_connect_full_access("h2", &Access::FullControl, policy)
            .is_none());
    }
    auth.set_require_approval(true).unwrap();
    assert!(auth
        .grant_connect_full_access("h2", &Access::FullControl, RemotePolicy::Unrestricted)
        .is_none());
    assert_eq!(auth.device("h2").unwrap().access, Access::ViewOnly);

    auth.set_require_approval(false).unwrap();
    let upgraded = auth
        .grant_connect_full_access("h2", &Access::FullControl, RemotePolicy::Unrestricted)
        .expect("upgraded");
    assert_eq!(upgraded.access, Access::FullControl);
    assert!(upgraded.approval_code_hash.is_none());
    assert_eq!(auth.device("h2").unwrap().access, Access::FullControl);
}
