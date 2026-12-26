use super::testing::*;
use super::*;

const KEY: &str = "0123456789abcdef0123456789abcdef";

fn torrent_bytes(name: &str) -> Vec<u8> {
    let info = format!(
        "d6:lengthi16384e4:name{}:{name}12:piece lengthi16384e6:pieces20:{}e",
        name.len(),
        name.chars().next().unwrap().to_string().repeat(20)
    );
    let announce = "https://tracker.example/announce";
    format!("d8:announce{}:{announce}4:info{info}e", announce.len()).into_bytes()
}

/// One row per torrent even when two engines hold it, with the tracker
/// it announces to; `hashes=all` names every torrent; a deleted tag is
/// gone from the torrents too.
#[tokio::test]
async fn the_shim_answers_like_qbittorrent() {
    let s = state_from("shim-fid", &format!("[daemon]\napi_key = \"{KEY}\"\n"));
    let a = torrent_bytes("alpha");
    let (ha, _) =
        add_torrent_bytes(&s.state, &a, "", "/tmp", "keep,drop", true, true, "race").unwrap();
    add_torrent_bytes(&s.state, &a, "", "/tmp", "keep,drop", true, true, "hoard").unwrap();
    assert!(s
        .state
        .store
        .lock()
        .unwrap()
        .tags_of(&ha)
        .contains(&"drop".to_string()));
    let (hb, _) = add_torrent_bytes(
        &s.state,
        &torrent_bytes("bravo"),
        "",
        "/tmp",
        "",
        true,
        true,
        "hoard",
    )
    .unwrap();

    let r = qbit_torrents_info(
        State(s.state.clone()),
        RawQuery(None),
        keyed(KEY),
        String::new(),
    )
    .await;
    let rows = body_json(r).await;
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2, "alpha once, bravo once: {rows:?}");
    assert!(rows
        .iter()
        .all(|r| r["tracker"] == "https://tracker.example/announce"));

    let mut form = Fields::new();
    form.insert("hashes".into(), "all".into());
    let mut all = qbit_hashes(&s.state, &form);
    all.sort();
    let mut want = vec![ha.clone(), hb];
    want.sort();
    assert_eq!(all, want);

    let mut form = Fields::new();
    form.insert("tags".into(), "drop".into());
    qbit_delete_tags(
        State(s.state.clone()),
        RawQuery(None),
        keyed(KEY),
        Form(form),
    )
    .await;
    assert_eq!(
        s.state.store.lock().unwrap().tags_of(&ha),
        vec!["keep".to_string()]
    );
}

/// A bulk verb is one transaction: every torrent it names changes, or none.
/// One commit per hash held the store for half an hour on a large library.
#[tokio::test]
async fn a_bulk_verb_writes_its_torrents_in_one_commit() {
    let s = state_from(
        "shim-onecommit",
        &format!(
            "[daemon]
api_key = \"{KEY}\"
"
        ),
    );
    let add = |name: &str| {
        let bytes = torrent_bytes(name);
        add_torrent_bytes(&s.state, &bytes, "", "/tmp", "", false, true, "hoard")
            .unwrap()
            .0
    };
    let (first, second) = (add("alpha"), add("bravo"));
    let mut form = Fields::new();
    form.insert("hashes".into(), format!("{first}|{second}"));
    form.insert("tags".into(), "new".into());
    form.insert("category".into(), "films".into());
    // The second torrent refuses every write: what the verb wrote to the first
    // one before reaching it must not stay.
    s.state.store.lock().unwrap().execute_batch_for_tests(&format!(
        "CREATE TRIGGER refuse BEFORE UPDATE ON torrents WHEN NEW.info_hash = '{second}'          BEGIN SELECT RAISE(ABORT, 'refused'); END"
    ));

    assert!(set_paused(&s.state, &form, true).is_err());
    assert!(retag(&s.state, &form, true).is_err());
    qbit_set_category(
        State(s.state.clone()),
        RawQuery(None),
        keyed(KEY),
        Form(form),
    )
    .await;
    qbit_set_force_start(
        State(s.state.clone()),
        RawQuery(None),
        keyed(KEY),
        format!("hashes={first}|{second}&value=true"),
    )
    .await;

    let store = s.state.store.lock().unwrap();
    assert!(store.paused_hashes("hoard").unwrap().is_empty(), "pause");
    assert!(store.tags_of(&first).is_empty(), "addTags");
    assert_eq!(
        store.category_of(&first, "hoard").unwrap_or_default(),
        "",
        "setCategory"
    );
    assert!(store.pinned("hoard").unwrap().is_empty(), "setForceStart");
}

/// A verb over the whole catalogue lets the store go between two packets:
/// someone waiting for it gets in while the verb is half done.
#[tokio::test]
async fn a_verb_over_the_whole_catalogue_lets_others_in_on_the_way() {
    let s = state_from("shim-packets", &format!("[daemon]\napi_key = \"{KEY}\"\n"));
    let n = 2 * crate::selection::BULK_TX + 500;
    s.state
        .store
        .lock()
        .unwrap()
        .execute_batch_for_tests(&format!(
            "WITH RECURSIVE c(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM c WHERE i < {n} - 1)
             INSERT INTO torrents (info_hash, session, torrent)
             SELECT printf('%040x', i), 'hoard', x'00' FROM c"
        ));
    let (first, last) = (format!("{:040x}", 0), format!("{:040x}", n - 1));

    /// Takes the store over and over until it finds the first and the last
    /// torrent in two different states, or `stop` is set.
    fn watch(
        state: &AppState,
        first: &str,
        last: &str,
        read: fn(&crate::store::Store, &str) -> String,
    ) -> (
        Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<bool>,
    ) {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (state, first, last, done) = (
            state.clone(),
            first.to_string(),
            last.to_string(),
            stop.clone(),
        );
        let t = std::thread::spawn(move || {
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                {
                    let store = state.store.lock().unwrap();
                    if read(&store, &first) != read(&store, &last) {
                        return true;
                    }
                }
                std::thread::sleep(std::time::Duration::from_micros(50));
            }
            false
        });
        (stop, t)
    }
    let tags = |st: &crate::store::Store, h: &str| st.tags_of(h).join(",");
    let category =
        |st: &crate::store::Store, h: &str| st.category_of(h, "hoard").unwrap_or_default();

    let mut form = Fields::new();
    form.insert("hashes".into(), "all".into());
    form.insert("tags".into(), "new".into());
    form.insert("category".into(), "films".into());
    let args = || (State(s.state.clone()), RawQuery(None), keyed(KEY));

    let (stop, seen) = watch(&s.state, &first, &last, tags);
    let (a, b, c) = args();
    let r = qbit_add_tags(a, b, c, Form(form.clone())).await;
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(r.status(), StatusCode::OK);
    assert!(seen.join().unwrap(), "addTags held the store throughout");

    let (stop, seen) = watch(&s.state, &first, &last, category);
    let (a, b, c) = args();
    let r = qbit_set_category(a, b, c, Form(form.clone())).await;
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(r.status(), StatusCode::OK);
    assert!(
        seen.join().unwrap(),
        "setCategory held the store throughout"
    );

    let (stop, seen) = watch(&s.state, &first, &last, tags);
    let (a, b, c) = args();
    let r = qbit_delete_tags(a, b, c, Form(form.clone())).await;
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(r.status(), StatusCode::OK);
    assert!(seen.join().unwrap(), "deleteTags held the store throughout");

    // And every torrent was reached.
    let store = s.state.store.lock().unwrap();
    for h in [&first, &last] {
        assert!(store.tags_of(h).is_empty());
        assert_eq!(store.category_of(h, "hoard").as_deref(), Some("films"));
    }
}
