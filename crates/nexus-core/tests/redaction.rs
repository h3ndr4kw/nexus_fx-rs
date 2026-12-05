//! `{:?}` on anything that carries a password or passphrase must not print it.

use nexus_core::connection::algorithms::build_algorithms;
use nexus_core::connection::ssh::{SshAuth, SshEndpoint, SshSpec};
use nexus_core::files::models::ExplorerNodeTarget;
use nexus_core::sessions::manager::{PrivateKeyRef, ResolvedRoute};
use nexus_core::sessions::model::SessionProfile;
use nexus_core::settings::Settings;

const SECRET: &str = "hunter2-SECRET";

fn assert_hidden(shown: &str) {
    assert!(!shown.contains(SECRET), "secret leaked: {shown}");
}

fn profile() -> SessionProfile {
    let mut p = SessionProfile::new("sess_a".into(), "Alpha".into(), chrono::Local::now().naive_local());
    p.host = "example.test".into();
    p.password = SECRET.into();
    p.private_key_passphrase = Some(SECRET.into());
    p.custom_jump_password = Some(SECRET.into());
    p
}

fn endpoint(auth: SshAuth) -> SshEndpoint {
    SshEndpoint { host: "h".into(), port: 22, fallback_host: None, username: "u".into(), auth }
}

#[test]
fn ssh_auth_endpoint_and_spec_hide_secrets() {
    let key = SshAuth::Key { path: "/k".into(), passphrase: Some(SECRET.into()), password: SECRET.into() };
    for auth in [SshAuth::Password(SECRET.into()), key] {
        let shown = format!("{auth:?}");
        assert_hidden(&shown);
        assert!(shown.contains("<redacted>"), "{shown}");
        let ep = endpoint(auth.clone());
        assert_hidden(&format!("{ep:?}"));
        let spec = SshSpec {
            target: ep.clone(),
            jump: Some(ep),
            algorithms: build_algorithms("auto", ""),
            home: "/home".into(),
        };
        assert_hidden(&format!("{spec:?}"));
        assert_hidden(&format!("{spec:#?}"));
    }
    // Everything else still prints, and an empty secret says so.
    let shown = format!("{:?}", SshAuth::Key { path: "/k/id".into(), passphrase: None, password: String::new() });
    assert!(shown.contains("/k/id") && shown.contains("<empty>") && shown.contains("None"), "{shown}");
}

#[test]
fn session_profile_and_routes_hide_secrets() {
    let p = profile();
    let shown = format!("{p:?}");
    assert_hidden(&shown);
    assert!(shown.contains("Alpha") && shown.contains("example.test"), "{shown}");
    let route = ResolvedRoute {
        target: p,
        jump_host: Some("jump".into()),
        jump_port: 22,
        jump_fallback_host: None,
        jump_username: Some("j".into()),
        jump_password: Some(SECRET.into()),
        jump_private_key: Some(PrivateKeyRef { path: "/k".into(), passphrase: Some(SECRET.into()) }),
    };
    let shown = format!("{route:?}");
    assert_hidden(&shown);
    assert!(shown.contains("jump"), "{shown}");
    assert_hidden(&format!("{:#?}", route.jump_private_key));
}

#[test]
fn explorer_target_and_settings_hide_secrets() {
    let mut t = ExplorerNodeTarget::local();
    t.password = SECRET.into();
    t.jump_password = Some(SECRET.into());
    assert_hidden(&format!("{t:?}"));

    // Blocks the app does not know are kept verbatim and may hold anything.
    let s = Settings { unknown_blocks: vec![format!("remembered_password: {SECRET}\n")], ..Default::default() };
    let shown = format!("{s:?}");
    assert_hidden(&shown);
    assert!(shown.contains("nexus_pulse_style"), "{shown}");
}
