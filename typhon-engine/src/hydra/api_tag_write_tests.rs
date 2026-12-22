//! What a tag write leaves alone: the tags of a torrent when the body says
//! nothing usable.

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
