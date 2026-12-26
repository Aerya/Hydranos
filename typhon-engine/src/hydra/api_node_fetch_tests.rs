//! Bringing a torrent here from a node: what the node hands over is the
//! torrent that was asked for, or nothing is added.

use super::testing::*;
use super::*;

const KEY: &str = "0123456789abcdef0123456789abcdef";

fn torrent(name: &str) -> (Vec<u8>, String) {
    let mut b = format!(
        "d4:infod6:lengthi16384e4:name{}:{name}12:piece lengthi16384e6:pieces20:",
        name.len()
    )
    .into_bytes();
    b.extend_from_slice(&[0xCD; 20]);
    b.extend_from_slice(b"ee");
    let meta = typhon_engine::torrent::metainfo::parse_torrent_bytes(&b).unwrap();
    let hash = typhon_engine::torrent::hex_encode(&meta.info_hash);
    (b, hash)
}

#[tokio::test]
async fn a_fetch_from_a_node_adds_the_torrent_asked_for_and_no_other() {
    let s = state_from(
        "node-fetch-hash",
        &format!("[daemon]\napi_key = \"{KEY}\"\n"),
    );
    let dir = std::env::temp_dir().join(format!("hydra-node-fetch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    put_category(&s.state, "films", "race", &dir.display().to_string());
    let (served, held) = torrent("node-fetch-held");
    let (_, asked) = torrent("node-fetch-asked");
    let app = axum::Router::new()
        .route(
            "/api/torrents/:hash/torrent",
            axum::routing::get(move || async move { served }),
        )
        .route(
            "/api/engines",
            axum::routing::get(|| async {
                Json(serde_json::json!([{"id": "hoard", "listen_port": 1}]))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    s.store
        .lock()
        .unwrap()
        .put_node(&crate::store::Node {
            name: "nas".into(),
            url,
            api_key: "k".into(),
            enabled: true,
            added_at: 0,
            fingerprint: String::new(),
        })
        .unwrap();
    let fetch = |hash: String| {
        let state = s.state.clone();
        async move {
            let resp = post_node_fetch(
                State(state),
                Path("nas".into()),
                RawQuery(None),
                keyed(KEY),
                serde_json::json!({"info_hash": hash, "engine": "race", "category": "films"})
                    .to_string(),
            )
            .await;
            let status = resp.status();
            (status, body_json(resp).await)
        }
    };
    let (status, v) = fetch(asked.clone()).await;
    assert!(
        find_torrent(&s.state, &held).is_none(),
        "another torrent was added: {status} {v}"
    );
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{v}");
    assert!(find_torrent(&s.state, &asked).is_none());
    // The one it does hold is taken, however its hash is written.
    let (status, v) = fetch(held.to_uppercase()).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert!(find_torrent(&s.state, &held).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
