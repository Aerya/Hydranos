//! A fact the store could not give is not "no tag, no category, not paused":
//! a pass that cannot read acts on nothing.

use super::*;
use crate::api::testing::{state_from, TestState};
use crate::rules::{Action, Cond, Node, Op, Trigger};

fn st(tag: &str) -> TestState {
    state_from(
        tag,
        "[daemon]\napi_key = \"0123456789abcdef0123456789abcdef\"\n",
    )
}

/// A seed of the hoard engine with its file, wearing `tag` when there is one.
fn seeded(s: &TestState, name: &str, tag: Option<&str>) -> (String, std::path::PathBuf) {
    let dir = s.dir.join("data");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, vec![7u8; 16384]).unwrap();
    let mut blob = format!(
        "d4:infod6:lengthi16384e4:name{}:{name}12:piece lengthi16384e6:pieces20:",
        name.len()
    )
    .into_bytes();
    let mut piece = [0xABu8; 20];
    for (i, b) in name.bytes().enumerate().take(20) {
        piece[i] = b;
    }
    blob.extend_from_slice(&piece);
    blob.extend_from_slice(b"ee");
    let (hash, _) = crate::api::add_torrent_bytes(
        &s.state,
        &blob,
        "",
        dir.to_str().unwrap(),
        "",
        false,
        true,
        "hoard",
    )
    .expect("added");
    if let Some(t) = tag {
        let store = s.state.store.lock().unwrap();
        store.set_tags(&hash, &[t.to_string()]).unwrap();
    }
    (hash, file)
}

fn held(s: &TestState, hash: &str) -> bool {
    let engine = s.state.engines.get("hoard").unwrap();
    engine
        .manager
        .get(&crate::store::hex20(hash).unwrap())
        .is_some()
}

/// Delete, files included, whatever does not wear `keep`.
fn delete_untagged() -> Workflow {
    Workflow {
        id: "del".into(),
        name: "del".into(),
        enabled: true,
        position: 0,
        trigger: Trigger::Schedule,
        interval_secs: rules::DEFAULT_INTERVAL_SECS,
        when: Node::Cond(Cond {
            field: "tags".into(),
            op: Op::NotHasTag,
            value: "keep".into(),
            hold: None,
            tag: None,
        }),
        then: vec![Action::Delete { with_files: true }],
        cap: rules::DEFAULT_CAP,
    }
}

/// The scan of the store fails on one row: the pass is refused whole, for the
/// torrents after it were not read either.
#[test]
fn a_scan_that_fails_part_of_the_way_deletes_nothing() {
    let s = st("unreadable-scan");
    let kept: Vec<_> = ["ka", "kb", "kc"]
        .iter()
        .map(|n| seeded(&s, n, Some("keep")))
        .collect();
    let w = delete_untagged();
    assert_eq!(run_one(&s.state, &w, true)["matched"], 0, "witness");
    s.state
        .store
        .lock()
        .unwrap()
        .execute_batch_for_tests(&format!(
            "ALTER TABLE torrents RENAME TO torrents_data;
         CREATE VIEW torrents AS SELECT info_hash, session, torrent, save_path, category,
             added_time, completed_time, seeding_time, tags,
             CASE WHEN info_hash = '{}' THEN abs(-9223372036854775807 - 1) ELSE paused END AS paused
         FROM torrents_data;",
            kept[1].0
        ));
    let out = run_one(&s.state, &w, false);
    for (hash, file) in &kept {
        assert!(held(&s, hash), "{hash} is tagged keep: {out}");
        assert!(file.exists(), "and so is its file: {out}");
    }
    assert!(out["error"].is_string(), "the pass says it failed: {out}");
}

/// One row whose values cannot be read: that torrent is left out, and the pass
/// still does its work on the others.
#[test]
fn a_torrent_whose_row_cannot_be_read_is_left_alone_and_the_others_are_not() {
    let s = st("unreadable-row");
    let (kept, kept_file) = seeded(&s, "kept", Some("keep"));
    let (plain, plain_file) = seeded(&s, "plain", None);
    s.state
        .store
        .lock()
        .unwrap()
        .execute_batch_for_tests(&format!(
            "UPDATE torrents SET added_time = 'junk' WHERE info_hash = '{kept}'"
        ));
    let out = run_one(&s.state, &delete_untagged(), false);
    assert!(held(&s, &kept) && kept_file.exists(), "tagged keep: {out}");
    assert!(!held(&s, &plain) && !plain_file.exists(), "untagged: {out}");
    assert_eq!(out["applied"], 1, "{out}");
}

/// The engine holds a torrent the store has no row for: whether it wears the
/// tag is not known.
#[test]
fn a_torrent_the_store_does_not_know_is_left_alone() {
    let s = st("unreadable-absent");
    let (hash, file) = seeded(&s, "rowless", None);
    s.state
        .store
        .lock()
        .unwrap()
        .execute_batch_for_tests("DELETE FROM torrents");
    let out = run_one(&s.state, &delete_untagged(), false);
    assert!(held(&s, &hash) && file.exists(), "{out}");
}

/// The last look before a delete cannot read the torrent's facts: no delete.
#[test]
fn a_last_look_that_cannot_read_does_not_delete() {
    let s = st("unreadable-last-look");
    let (hash, file) = seeded(&s, "plain", None);
    let m = rulesrun::Match {
        info_hash: hash.clone(),
        name: "plain".into(),
        engine: "hoard".into(),
        total_size: 16384.0,
        payload: None,
        actions: vec![Action::Delete { with_files: true }],
    };
    s.state.store.break_connections_for_tests();
    let mut report = rulesrun::PassReport::default();
    apply_matches(
        &s.state,
        &delete_untagged(),
        &[m],
        &Default::default(),
        &mut report,
        None,
    );
    assert!(held(&s, &hash) && file.exists(), "{report:?}");
    assert_eq!((report.applied, report.skipped), (0, 1), "{report:?}");
}

/// A preview that could not read the store says so rather than describing
/// torrents with no tag.
#[test]
fn a_preview_over_an_unreadable_store_is_an_error() {
    let s = st("unreadable-preview");
    seeded(&s, "plain", Some("keep"));
    let mut w = delete_untagged();
    w.trigger = Trigger::Added;
    assert!(preview_added(&s.state, &w).is_ok(), "witness");
    s.state.store.break_connections_for_tests();
    assert!(preview_added(&s.state, &w).is_err());
    assert!(preview_completion(&s.state, &w).is_err());
}
