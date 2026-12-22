//! The configuration file is written whole, by one writer at a time, and only
//! with text the daemon could load again.

use super::testing::*;
use super::*;

const KEY: &str = "0123456789abcdef0123456789abcdef";

fn st(tag: &str) -> TestState {
    state_from(
        tag,
        &format!("[daemon]\napi_key = \"{KEY}\"\napi_port = 8199\n"),
    )
}

fn add_table(doc: &str, name: &str) -> Result<String, String> {
    crate::tomledit::set_toml_table(doc, name, &[("k".to_string(), "1".to_string())])
}

/// A value of the wrong type is valid TOML and a daemon that cannot start:
/// refused with a 400, the file as it was, the running config untouched.
#[tokio::test]
async fn a_setting_of_the_wrong_type_is_refused_and_the_file_is_unchanged() {
    let s = st("cfgw-badtype");
    let before = std::fs::read_to_string(&s.config_path).unwrap();
    for value in [r#""abc""#, "70000"] {
        let body =
            format!(r#"{{"changes":[{{"section":"daemon","key":"api_port","value":{value}}}]}}"#);
        let resp = post_settings(State(s.state.clone()), RawQuery(None), keyed(KEY), body).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{value}");
        assert_eq!(
            std::fs::read_to_string(&s.config_path).unwrap(),
            before,
            "{value}: nothing written"
        );
    }
    assert_eq!(s.cfg().daemon.api_port, 8199);
}

/// The new text arrives by replacing the file, not by truncating it first: a
/// second name for the old file still holds the old text, whole.
#[test]
fn an_edit_replaces_the_file_instead_of_truncating_it() {
    let s = st("cfgw-replace");
    let alias = s.dir.join("alias.toml");
    std::fs::hard_link(&s.config_path, &alias).unwrap();
    let old = std::fs::read_to_string(&alias).unwrap();
    assert!(edit_config(&s.state, |doc| add_table(doc, "alpha")));
    assert!(std::fs::read_to_string(&s.config_path)
        .unwrap()
        .contains("[alpha]"));
    assert_eq!(
        std::fs::read_to_string(&alias).unwrap(),
        old,
        "the old file was not rewritten in place"
    );
    let leftovers: Vec<_> = std::fs::read_dir(&s.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[cfg(unix)]
#[test]
fn an_edit_keeps_the_mode_of_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let s = st("cfgw-mode");
    std::fs::set_permissions(&s.config_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(edit_config(&s.state, |doc| add_table(doc, "alpha")));
    assert_eq!(
        std::fs::metadata(&s.config_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}

/// Two edits at once both land: the second reads what the first wrote.
#[test]
fn two_edits_at_once_both_land() {
    let s = st("cfgw-two");
    let slow = {
        let state = s.state.clone();
        std::thread::spawn(move || {
            edit_config(&state, |doc| {
                std::thread::sleep(std::time::Duration::from_millis(400));
                add_table(doc, "alpha")
            })
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(100));
    let fast = {
        let state = s.state.clone();
        std::thread::spawn(move || edit_config(&state, |doc| add_table(doc, "beta")))
    };
    assert!(slow.join().unwrap());
    assert!(fast.join().unwrap());
    let text = std::fs::read_to_string(&s.config_path).unwrap();
    assert!(
        text.contains("[alpha]") && text.contains("[beta]"),
        "{text}"
    );
}

/// `[mcp] torrent_roots` is written in the file by hand: no route changes it,
/// whatever section and key a request names.
#[tokio::test]
async fn no_route_writes_the_torrent_roots() {
    let s = state_from(
        "cfgw-roots",
        &format!("[daemon]\napi_key = \"{KEY}\"\napi_port = 8199\n\n[mcp]\ntorrent_roots = []\n"),
    );
    let before = std::fs::read_to_string(&s.config_path).unwrap();
    let body = r#"{"changes":[{"section":"mcp","key":"torrent_roots","value":["/etc","/root"]}]}"#;
    let resp = post_settings(
        State(s.state.clone()),
        RawQuery(None),
        keyed(KEY),
        body.to_string(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        std::fs::read_to_string(&s.config_path).unwrap(),
        before,
        "nothing written"
    );

    // The shared editor every other route goes through refuses it too, and
    // still takes any other edit.
    assert!(!edit_config(&s.state, |doc| {
        crate::tomledit::set_toml_value(doc, "mcp", "torrent_roots", "[\"/etc\"]")
    }));
    assert!(edit_config(&s.state, |doc| add_table(doc, "alpha")));
    assert_eq!(
        std::fs::read_to_string(&s.config_path)
            .unwrap()
            .matches("torrent_roots = []")
            .count(),
        1
    );
}

/// The settings reset rewrites the file from the defaults and carries the
/// secrets over; the list of folders the operator wrote there is carried too,
/// not wiped, and a reset is no way to change it.
#[tokio::test]
async fn a_settings_reset_keeps_the_torrent_roots() {
    let s = state_from(
        "cfgw-reset-roots",
        &format!("[daemon]\napi_key = \"{KEY}\"\napi_port = 8199\n\n[mcp]\ntorrent_roots = [\"/srv/watch\", \"/mnt/user/drop\"]\n"),
    );
    let resp = post_settings_reset(State(s.state.clone()), RawQuery(None), keyed(KEY)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let text = std::fs::read_to_string(&s.config_path).unwrap();
    let doc: toml::Value = toml::from_str(&text).unwrap();
    let roots: Vec<&str> = doc["mcp"]["torrent_roots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(roots, ["/srv/watch", "/mnt/user/drop"], "{text}");
}

async fn save(s: &TestState, section: &str, key: &str, value: serde_json::Value) -> Response {
    let body = serde_json::json!({"changes": [{"section": section, "key": key, "value": value}]});
    post_settings(
        State(s.state.clone()),
        RawQuery(None),
        keyed(KEY),
        body.to_string(),
    )
    .await
}

/// What the start refuses, the settings refuse: the file is left as it was
/// and still loads.
#[tokio::test]
async fn a_setting_the_start_would_refuse_is_not_written() {
    let s = state_from(
        "cfgw-startcheck",
        &format!(
            "[daemon]\napi_key = \"{KEY}\"\nmemory_alert_mb = 2048\n\
             node_trusted_networks = [\"198.51.100.0/24\"]\n\
             [race]\ntrusted_proxies = [\"192.0.2.1\"]\n\
             [network.interface_dns]\nwg0 = [\"192.0.2.53\"]\n"
        ),
    );
    let before = std::fs::read_to_string(&s.config_path).unwrap();
    Config::load(&s.config_path).expect("control: loads");
    for (section, key, value) in [
        ("daemon", "memory_alert_mb", serde_json::json!(-1)),
        (
            "daemon",
            "node_trusted_networks",
            serde_json::json!(["lan"]),
        ),
        ("race", "trusted_proxies", serde_json::json!(["proxy"])),
        (
            "network.interface_dns",
            "wg0",
            serde_json::json!(["127.0.0.1"]),
        ),
    ] {
        let r = save(&s, section, key, value).await;
        let status = r.status();
        let answer = body_json(r).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key}: {answer}");
        assert!(
            answer["error"].as_str().unwrap().contains(key)
                || answer["error"].as_str().unwrap().contains("interface_dns"),
            "{key}: {answer}"
        );
        assert_eq!(
            std::fs::read_to_string(&s.config_path).unwrap(),
            before,
            "{key}"
        );
    }
    let r = save(&s, "daemon", "memory_alert_mb", serde_json::json!(0)).await;
    assert_eq!(r.status(), StatusCode::OK, "a good value is still written");
    Config::load(&s.config_path).expect("loads");
}

/// The other routes that edit the file go through the same check; a file that
/// already fails it (edited by hand since the start) can still be edited.
#[test]
fn an_edit_the_start_would_refuse_is_not_written() {
    let s = st("cfgw-startcheck-edit");
    let negative = |doc: &str| {
        crate::tomledit::set_toml_table(
            doc,
            "daemon",
            &[("memory_alert_mb".to_string(), "-1".to_string())],
        )
    };
    let before = std::fs::read_to_string(&s.config_path).unwrap();
    assert!(!edit_config(&s.state, negative));
    assert_eq!(std::fs::read_to_string(&s.config_path).unwrap(), before);
    std::fs::write(&s.config_path, negative(&before).unwrap()).unwrap();
    assert!(edit_config(&s.state, |doc| add_table(doc, "alpha")));
}

/// A value of the wrong type for an engine's own block is refused like one
/// for `[race]`; a file that already holds one can still be edited.
#[tokio::test]
async fn a_mistyped_engine_key_is_refused_and_named() {
    let toml = |timeout: &str| {
        format!(
            "[daemon]\napi_key = \"{KEY}\"\ncreate_torrent_folder = false\n\
             [[engine]]\nname = \"vpn7\"\nrole = \"race\"\n\
             [engine.session]\nbind_interface = \"wg0\"\npeer_timeout = {timeout}\n"
        )
    };
    let s = state_from("cfgw-enginekey", &toml("300"));
    let before = std::fs::read_to_string(&s.config_path).unwrap();
    for (key, value) in [
        ("peer_timeout", serde_json::json!(-1)),
        ("bind_interface", serde_json::json!(5)),
    ] {
        let r = save(&s, "engine.session", key, value).await;
        let status = r.status();
        let answer = body_json(r).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key}: {answer}");
        let e = answer["error"].as_str().unwrap();
        assert!(e.contains(key) && e.contains("vpn7"), "{e}");
        assert_eq!(std::fs::read_to_string(&s.config_path).unwrap(), before);
    }
    let s = state_from("cfgw-enginekey-old", &toml("-1"));
    let r = save(
        &s,
        "daemon",
        "create_torrent_folder",
        serde_json::json!(true),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK, "{}", body_json(r).await);
}

/// The reset keeps what protects the operator, and names what it drops.
#[tokio::test]
async fn a_settings_reset_keeps_the_protections_and_names_the_rest() {
    let s = state_from(
        "cfgw-reset-protections",
        &format!(
            "announce_cleartext_passkey = \"refuse\"\n\
             [daemon]\napi_key = \"{KEY}\"\ntls_cert = \"/tls/cert.pem\"\n\
             tls_key = \"/tls/key.pem\"\ndns_no_host_fallback = true\n\
             private_files = true\nexit_probe = false\n\
             allowed_hosts = [\"hydra.lan\"]\n\
             [race]\nlisten_port = 26991\ntrusted_proxies = [\"192.0.2.1\"]\n\
             [hoard]\ntrusted_proxies = []\n\
             [announce_passkeys]\n\"t.example\" = \"SECRETVALUE\"\n\
             [[engine]]\nname = \"vpn7\"\nrole = \"race\"\n"
        ),
    );
    let r = post_settings_reset(State(s.state.clone()), RawQuery(None), keyed(KEY)).await;
    assert_eq!(r.status(), StatusCode::OK);
    let answer = body_json(r).await;
    let text = std::fs::read_to_string(&s.config_path).unwrap();
    let c = Config::load(&s.config_path).expect("loads");
    assert_eq!(c.announce_cleartext_passkey, "refuse", "{text}");
    assert!(c.daemon.tls_enabled(), "https stays on");
    assert_eq!(c.daemon.tls_cert, "/tls/cert.pem");
    assert!(c.daemon.dns_no_host_fallback);
    assert!(c.daemon.private_files);
    assert_eq!(c.daemon.exit_probe, Some(false));
    assert_eq!(c.daemon.allowed_hosts, ["hydra.lan"]);
    assert_eq!(c.race.trusted_proxies, Some(vec!["192.0.2.1".to_string()]));
    assert_eq!(c.hoard.trusted_proxies, Some(vec![]));
    let names = |k: &str| -> Vec<String> {
        answer[k]
            .as_array()
            .unwrap_or_else(|| panic!("no {k}: {answer}"))
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    for k in [
        "daemon.tls_cert",
        "daemon.tls_key",
        "announce_cleartext_passkey",
        "race.trusted_proxies",
    ] {
        assert!(names("preserved").contains(&k.to_string()), "{k}: {answer}");
    }
    assert_eq!(
        names("reset"),
        ["announce_passkeys", "engine", "race.listen_port"],
        "{answer}"
    );
    assert!(!answer.to_string().contains("SECRETVALUE"), "{answer}");
}

/// Half a TLS pair, or a list the start refuses, is not carried over: the
/// file a reset writes always loads.
#[tokio::test]
async fn a_settings_reset_writes_a_file_that_loads() {
    let s = state_from(
        "cfgw-reset-loads",
        &format!(
            "[daemon]\napi_key = \"{KEY}\"\ntls_cert = \"/tls/cert.pem\"\n\
             [race]\ntrusted_proxies = [\"proxy\"]\n"
        ),
    );
    let r = post_settings_reset(State(s.state.clone()), RawQuery(None), keyed(KEY)).await;
    assert_eq!(r.status(), StatusCode::OK);
    let c = Config::load(&s.config_path).expect("loads");
    assert_eq!(c.daemon.tls_cert, "");
    assert_eq!(c.race.trusted_proxies, None);
}

/// The file does not parse any more: the reset takes what it always keeps from
/// the configuration that is running, not from a file it cannot read.
#[tokio::test]
async fn a_reset_over_an_unreadable_file_keeps_what_is_running() {
    let hash = "$2b$12$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ01234";
    let s = state_from(
        "cfgw-reset-unreadable",
        &format!(
            "[daemon]\napi_key = \"{KEY}\"\ndata_dir = \"/srv/state\"\n\
             download_roots = [\"/srv/downloads\"]\nprivate_files = true\n\
             [auth]\nusername = \"admin\"\npassword_hash = \"{hash}\"\n\
             [mcp]\ntorrent_roots = [\"/srv/watch\"]\n"
        ),
    );
    std::fs::write(&s.config_path, "[daemon").unwrap();
    let r = post_settings_reset(State(s.state.clone()), RawQuery(None), keyed(KEY)).await;
    let status = r.status();
    let answer = body_json(r).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    assert!(
        key_authorised(&s.state, &keyed(KEY), ""),
        "the API key still opens: {answer}"
    );
    let c = Config::load(&s.config_path).expect("loads");
    assert_eq!(c.daemon.api_key, KEY);
    assert_eq!(c.daemon.data_dir, "/srv/state");
    assert_eq!(c.daemon.download_roots, ["/srv/downloads"]);
    assert!(c.daemon.private_files);
    assert_eq!(c.auth.username, "admin");
    assert_eq!(c.auth.password_hash, hash);
    assert_eq!(c.mcp.torrent_roots, ["/srv/watch"]);
    assert_eq!(c.race.trusted_proxies, None, "absent stays absent");
    assert_eq!(
        std::fs::read_to_string(answer["backup"].as_str().unwrap()).unwrap(),
        "[daemon",
        "the file as it was is still backed up"
    );
}
