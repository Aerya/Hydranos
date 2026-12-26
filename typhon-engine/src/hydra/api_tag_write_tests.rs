//! What a tag write leaves alone: the tags of a torrent when the body says
//! nothing usable, and the tags one copy wears when another is labelled.

use super::testing::*;
use super::*;
use tower::ServiceExt;

const KEY: &str = "0123456789abcdef0123456789abcdef";

fn torrent_bytes(name: &str) -> Vec<u8> {
    let info = format!(
        "d6:lengthi16384e4:name{}:{name}12:piece lengthi16384e6:pieces20:{}e",
        name.len(),
        "T".repeat(20)
    );
    let announce = "https://tracker.example/announce";
    format!("d8:announce{}:{announce}4:info{info}e", announce.len()).into_bytes()
}

fn add(s: &TestState, name: &str, tags: &str, engine: &str) -> String {
    add_torrent_bytes(
        &s.state,
        &torrent_bytes(name),
        "",
        "/tmp",
        tags,
        true,
        true,
        engine,
    )
    .unwrap()
    .0
}

async fn post(s: &TestState, uri: &str, ctype: &str, body: &str) -> StatusCode {
    let req = axum::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("X-API-Key", KEY)
        .header("content-type", ctype)
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    super::router(s.state.clone())
        .oneshot(req)
        .await
        .unwrap()
        .status()
}

/// The tags of the copy one engine holds.
fn worn(s: &TestState, hash: &str, engine: &str) -> Vec<String> {
    let mut t = s
        .state
        .store
        .read()
        .unwrap()
        .facts_for_hashes(&[hash.to_string()], engine)
        .unwrap()
        .remove(hash)
        .expect("a copy there")
        .tags;
    t.sort();
    t
}

/// A torrent in two engines, `keep` on the race copy alone, as the list sets it
/// on the row that was clicked.
fn two_copies(tag: &str) -> (TestState, String) {
    let s = state_from(tag, &format!("[daemon]\napi_key = \"{KEY}\"\n"));
    let h = add(&s, "alpha", "", "race");
    add(&s, "alpha", "", "hoard");
    s.state
        .store
        .lock()
        .unwrap()
        .bulk_edit(
            &[(h.clone(), "race".into())],
            crate::store::BulkEdit::Tags {
                tags: &["keep".to_string()],
                add: true,
            },
        )
        .unwrap();
    assert_eq!(worn(&s, &h, "race"), ["keep"]);
    assert!(worn(&s, &h, "hoard").is_empty());
    (s, h)
}

/// A body that does not say which tags is a 400, not an empty list.
#[tokio::test]
async fn a_tag_write_without_a_list_of_tags_changes_nothing() {
    for engine in ["hoard", "race"] {
        let s = state_from(
            &format!("tags-body-{engine}"),
            &format!("[daemon]\napi_key = \"{KEY}\"\n"),
        );
        let h = add(&s, "alpha", "keep", engine);
        let uri = format!("/api/{engine}/torrents/{h}/tags");
        for bad in [
            "",
            "{\"tags\": [\"a\"",
            "{\"tag\": [\"a\"]}",
            "{\"tags\": \"keep\"}",
            "{\"tags\": [1]}",
            "{\"tags\": null}",
        ] {
            let code = post(&s, &uri, "application/json", bad).await;
            assert_eq!(worn(&s, &h, engine), ["keep"], "{bad:?} cleared the tags");
            assert_eq!(code, StatusCode::BAD_REQUEST, "{bad:?}");
        }
        // Said outright, the list is replaced, and an empty one clears it.
        let code = post(&s, &uri, "application/json", "{\"tags\": [\"a\", \"b\"]}").await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(worn(&s, &h, engine), ["a", "b"]);
        let code = post(&s, &uri, "application/json", "{\"tags\": []}").await;
        assert_eq!(code, StatusCode::OK);
        assert!(worn(&s, &h, engine).is_empty());
    }
}

/// `addTags` and `removeTags` reach every copy and leave what each one wears.
#[tokio::test]
async fn a_shim_tag_edit_keeps_what_each_copy_wears() {
    let (s, h) = two_copies("tags-shim-copies");
    let form = format!("hashes={h}&tags=cross-seed");
    let ctype = "application/x-www-form-urlencoded";
    assert_eq!(
        post(&s, "/api/v2/torrents/addTags", ctype, &form).await,
        StatusCode::OK
    );
    assert_eq!(worn(&s, &h, "race"), ["cross-seed", "keep"]);
    assert_eq!(worn(&s, &h, "hoard"), ["cross-seed"]);
    assert_eq!(
        post(&s, "/api/v2/torrents/removeTags", ctype, &form).await,
        StatusCode::OK
    );
    assert_eq!(worn(&s, &h, "race"), ["keep"]);
    assert!(worn(&s, &h, "hoard").is_empty());
}

/// A workflow's `add_tags` does the same.
#[tokio::test]
async fn a_workflow_tag_keeps_what_each_copy_wears() {
    let (s, h) = two_copies("tags-rule-copies");
    let action = crate::rules::Action::AddTags {
        tags: vec!["seen".into()],
    };
    let w: crate::rules::Workflow = serde_json::from_value(serde_json::json!({
        "id": "w", "name": "w", "enabled": true, "trigger": "schedule",
        "when": {"kind": "all", "of": []},
        "then": [{"type": "add_tags", "tags": ["seen"]}],
    }))
    .unwrap();
    let m = crate::rulesrun::Match {
        info_hash: h.clone(),
        name: "alpha".into(),
        engine: "hoard".into(),
        total_size: 0.0,
        actions: vec![action],
        payload: None,
    };
    crate::rulesrun::apply(
        &s.state.engines,
        &s.state.store,
        &w,
        &m,
        &|_, _, _| {},
        &|_, _, _| Ok(()),
        &|_, _, _, _| Ok(()),
        &|_, _, _, _, _| Ok(()),
        &|_, _| Ok(()),
        &|_, _, _| Ok(false),
        None,
    )
    .unwrap();
    assert_eq!(worn(&s, &h, "race"), ["keep", "seen"]);
    assert_eq!(worn(&s, &h, "hoard"), ["seen"]);
}
