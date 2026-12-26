use super::*;

/// 03/10/2026: eleven torrents whose folder ended in a space were "set
/// location"-ed to it, re-added at the trimmed name, and stayed in error.
#[test]
fn a_location_keeps_the_trailing_space_of_its_folder() {
    // `/data` is only absolute on Unix; Windows needs a drive.
    let root = if cfg!(windows) { "C:" } else { "" };
    let p = location_path(&format!("{root}/data/sw_1/Purity  2016 ")).unwrap();
    assert_eq!(
        p,
        std::path::PathBuf::from(format!("{root}/data/sw_1/Purity  2016 "))
    );
    assert!(p.to_string_lossy().ends_with("Purity  2016 "));
    assert_eq!(
        location_path(&format!("{root}/data/tv/")).unwrap(),
        std::path::PathBuf::from(format!("{root}/data/tv"))
    );
    assert!(location_path("   ").is_err());
    assert!(location_path(&format!(" {root}/data")).is_err());
}

/// ⭐ THE REGRESSION TEST FOR 2026-09-16.
///
/// This is the exact body the browser sent for any selection over 500 rows.
/// It parsed without complaint, `filter` was dropped on the floor, `hashes`
/// defaulted to empty -- and empty meant the whole engine. A start aimed at
/// 70k torrents started 293k.
///
/// It must now be refused. If someone re-adds a `filter` field, they have to
/// implement it: this test fails the moment it parses again.
#[test]
fn the_body_that_started_the_whole_library_is_refused() {
    let body = r#"{"action":"start","filter":{"category":"Books","search":"","tracker":"","tag":"","state":""},"exclude":[]}"#;
    let parsed = serde_json::from_str::<BulkBody>(body);
    let err = parsed
        .err()
        .expect("a filter this API never implemented must not parse");
    assert!(
        err.to_string().contains("filter"),
        "the error must NAME the field, or the caller learns nothing: {err}"
    );
}

/// The same shape without the unknown key still parses -- and still means
/// nothing, because `all` was not set. The refusal of an empty selection
/// lives in `bulk_action`; this pins the value it reads.
#[test]
fn an_empty_selection_does_not_opt_into_everything() {
    let req: BulkBody =
        serde_json::from_str(r#"{"action":"start","hashes":[],"exclude":[]}"#).unwrap();
    assert!(req.hashes.is_empty());
    assert!(!req.all, "empty must never imply the whole engine");
}

#[test]
fn everything_is_reachable_but_only_on_purpose() {
    let req: BulkBody =
        serde_json::from_str(r#"{"action":"stop","hashes":[],"all":true}"#).unwrap();
    assert!(req.all);
}

#[test]
fn a_normal_selection_still_parses() {
    let req: BulkBody =
        serde_json::from_str(r#"{"action":"stop","hashes":["aa","BB"],"exclude":["cc"]}"#).unwrap();
    assert_eq!(req.hashes, vec!["aa", "BB"]);
    assert_eq!(req.exclude, vec!["cc"]);
    assert!(!req.all);
}

const KEY: &str = "0123456789abcdef0123456789abcdef";

/// One torrent held by the race and the hoard, a row each.
fn held_twice(tag: &str) -> (super::testing::TestState, String) {
    let s = super::testing::state_from(tag, &format!("[daemon]\napi_key = \"{KEY}\"\n"));
    let bytes = format!(
        "d4:infod6:lengthi16384e4:name5:alpha12:piece lengthi16384e6:pieces20:{}ee",
        "B".repeat(20)
    )
    .into_bytes();
    let mut hash = String::new();
    for engine in ["race", "hoard"] {
        hash = add_torrent_bytes(&s.state, &bytes, "", "/tmp", "", true, true, engine)
            .unwrap()
            .0;
    }
    for engine in ["race", "hoard"] {
        s.state
            .store
            .lock()
            .unwrap()
            .set_paused(&hash, engine, false)
            .unwrap();
    }
    (s, hash)
}

fn is_stopped(s: &super::testing::TestState, hash: &str, engine: &str) -> bool {
    let store = s.state.store.lock().unwrap();
    store
        .paused_hashes(engine)
        .unwrap()
        .iter()
        .any(|h| h == hash)
}

/// A stop sent to one engine is that engine's: the copy another one holds
/// keeps its own, and the counts are of the torrents that were named.
#[tokio::test]
async fn a_bulk_stop_or_start_is_for_the_engine_it_names() {
    let (s, hash) = held_twice("bulk-one-engine");
    let body = |action: &str| serde_json::json!({"action": action, "hashes": [&hash]}).to_string();

    let v = super::testing::body_json(bulk_action(&s.state, "hoard", &body("stop")).await).await;
    assert!(is_stopped(&s, &hash, "hoard"), "{v}");
    assert!(!is_stopped(&s, &hash, "race"), "the other copy: {v}");
    assert_eq!(
        (&v["matched"], &v["applied"], &v["failed"]),
        (&1.into(), &1.into(), &0.into()),
        "{v}"
    );

    // The race copy stopped by hand stays stopped when the hoard's starts.
    s.state
        .store
        .lock()
        .unwrap()
        .set_paused(&hash, "race", true)
        .unwrap();
    let v = super::testing::body_json(bulk_action(&s.state, "hoard", &body("start")).await).await;
    assert!(!is_stopped(&s, &hash, "hoard"), "{v}");
    assert!(is_stopped(&s, &hash, "race"), "restarted: {v}");
}

/// The store refuses the write: an error, and the engine is left as the store
/// still says it is.
#[tokio::test]
async fn a_bulk_start_the_store_refuses_is_an_error_and_starts_nothing() {
    let (s, hash) = held_twice("bulk-refused");
    let t = find_copy(&s.state, "hoard", &hash).expect("held");
    let paused = || t.is_paused.load(std::sync::atomic::Ordering::Relaxed);
    assert!(paused(), "added stopped");
    s.state.store.break_connections_for_tests();
    let body = serde_json::json!({"action": "start", "hashes": [&hash]}).to_string();
    let r = bulk_action(&s.state, "hoard", &body).await;
    assert!(paused(), "started although nothing was written");
    assert_eq!(r.status(), StatusCode::INTERNAL_SERVER_ERROR);
}
