//! A workflow's graduation to an engine it names, of the mode the torrent is
//! already in included: a hoard engine to a second one.
//!
//! The workflows are written as the API takes them, in JSON.

use super::*;
use crate::api::testing::{state_from, TestState};

const KEY: &str = "0123456789abcdef0123456789abcdef";
const SIZE: u64 = 16384;

/// Two hoard engines, two race engines, a hoard engine on I2P; the category
/// `films` is a hoard one, `rapide` a race one.
fn st(tag: &str) -> TestState {
    let engine = |id: &str, role: &str, port: u16, more: &str| {
        format!(
            "[[engine]]\nengine_id = \"{id}\"\nrole = \"{role}\"\n\
             [engine.session]\nlisten_port = {port}\n{more}\n"
        )
    };
    let s = state_from(
        tag,
        &format!(
            "[daemon]\napi_key = \"{KEY}\"\n\n{}{}{}",
            engine("hoard2", "hoard", 26981, ""),
            engine("vpn1", "race", 26982, ""),
            engine("hidden", "hoard", 26983, "i2p_sam = \"127.0.0.1:7656\""),
        ),
    );
    let films = s.dir.join("films");
    let fast = s.dir.join("fast");
    s.store
        .lock()
        .unwrap()
        .put_meta(
            "categories",
            &serde_json::json!({
                "films": {"save_path": films.to_str().unwrap(), "mode": "hoard"},
                "rapide": {"save_path": fast.to_str().unwrap(), "mode": "race"},
            })
            .to_string(),
        )
        .unwrap();
    s
}

fn torrent_bytes(name: &str) -> Vec<u8> {
    let piece = format!("{name:.<20}");
    format!(
        "d4:infod6:lengthi{SIZE}e4:name{}:{name}12:piece lengthi{SIZE}e6:pieces20:{piece}ee",
        name.len()
    )
    .into_bytes()
}

/// A finished torrent of `engine`, its file in the folder `dir`.
fn put(s: &TestState, engine: &str, name: &str, category: &str, dir: &str) -> String {
    let dir = s.dir.join(dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), vec![0u8; SIZE as usize]).unwrap();
    crate::api::add_torrent_bytes(
        &s.state,
        &torrent_bytes(name),
        category,
        dir.to_str().unwrap(),
        "",
        false,
        true,
        engine,
    )
    .expect("added")
    .0
}

fn holds(s: &TestState, engine: &str, hash: &str) -> bool {
    let ih = crate::store::hex20(hash).unwrap();
    s.engines.get(engine).unwrap().manager.get(&ih).is_some()
}

/// A workflow that graduates what `from` holds, on a timer.
fn graduating(id: &str, from: &str, action: serde_json::Value) -> Workflow {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": id, "enabled": true, "trigger": "schedule",
        "when": {"kind": "cond", "field": "engine", "op": "eq", "value": from},
        "then": [action],
    }))
    .unwrap()
}

fn to_engine(category: &str, engine: &str) -> serde_json::Value {
    serde_json::json!({"type": "graduate", "to": category, "engine": engine})
}

fn queued(s: &TestState) -> Vec<crate::store::Job> {
    s.store.lock().unwrap().pending_move_jobs().unwrap()
}

/// Run the queued jobs the way the runner does, to their end.
fn run_jobs(s: &TestState) -> usize {
    let mut n = 0;
    loop {
        let Some(job) = s.store.lock().unwrap().claim_next_job() else {
            return n;
        };
        let out = crate::jobsrun::run_job(&s.state, &job);
        s.store
            .lock()
            .unwrap()
            .job_finish(&job.id, out.as_ref().err().map_or("", |e| e))
            .unwrap();
        out.expect("the job ends well");
        n += 1;
    }
}

/// ⭐ Hoard to a second hoard: the job names the engine asked, moves the data
/// into the category's folder, and the torrent then lives in that engine only.
/// The next pass finds it done.
#[test]
fn a_workflow_graduates_a_torrent_to_a_second_engine_of_the_same_mode() {
    let s = st("grad-eng-move");
    let hash = put(&s, "hoard", "ma", "", "data");
    let w = graduating("w", "hoard", to_engine("films", "hoard2"));

    let out = run_one(&s.state, &w, false);
    assert_eq!((&out["applied"], &out["failed"]), (&1.into(), &0.into()));
    let jobs = queued(&s);
    assert_eq!(jobs.len(), 1);
    let p: serde_json::Value = serde_json::from_str(&jobs[0].params).unwrap();
    assert_eq!(p["from_engine"], "hoard");
    assert_eq!(p["to_engine"], "hoard2");
    assert_eq!(p["to_category"], "films");
    assert!(s.dir.join("data/ma").exists(), "nothing moves in the pass");

    assert_eq!(run_jobs(&s), 1);
    assert!(holds(&s, "hoard2", &hash) && !holds(&s, "hoard", &hash));
    assert!(s.dir.join("films/ma").exists() && !s.dir.join("data/ma").exists());
    assert_eq!(
        s.store.lock().unwrap().category_of(&hash, "hoard2"),
        Some("films".into())
    );

    run_one(&s.state, &w, false);
    assert!(queued(&s).is_empty(), "done, not done again");
}

/// Race to a second race, the files already in the category's folder and the
/// category already worn: the engine alone is what changes, and the file is
/// not touched.
#[test]
fn a_graduation_in_place_changes_the_engine_and_leaves_the_file() {
    let s = st("grad-eng-place");
    let hash = put(&s, "race", "pa", "rapide", "fast");
    let file = s.dir.join("fast/pa");
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    let w = graduating("w", "race", to_engine("rapide", "vpn1"));

    let out = run_one(&s.state, &w, false);
    assert_eq!(out["applied"], 1, "the category alone is not 'done': {out}");
    assert_eq!(run_jobs(&s), 1);
    assert!(holds(&s, "vpn1", &hash) && !holds(&s, "race", &hash));
    assert_eq!(std::fs::metadata(&file).unwrap().len(), SIZE);
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        before
    );
}

/// The engine named may be of the other mode, when it is not the first of it.
#[test]
fn a_graduation_to_the_other_mode_reaches_the_engine_named() {
    let s = st("grad-eng-other");
    put(&s, "race", "oa", "", "data");
    let w = graduating("w", "race", to_engine("films", "hoard2"));
    run_one(&s.state, &w, false);
    let p: serde_json::Value = serde_json::from_str(&queued(&s)[0].params).unwrap();
    assert_eq!(p["to_engine"], "hoard2");
}

/// Without an engine, or with an empty one, the category names it as before,
/// and the action is written back as it was read.
#[test]
fn without_an_engine_the_category_names_it() {
    for (n, action) in [
        serde_json::json!({"type": "graduate", "to": "films", "allow_breaking_hardlinks": false}),
        serde_json::json!({"type": "graduate", "to": "films", "engine": " "}),
    ]
    .into_iter()
    .enumerate()
    {
        let s = st(&format!("grad-eng-none{n}"));
        put(&s, "race", "na", "", "data");
        let kept = put(&s, "hoard", "nb", "", "data");
        let w = graduating("w", "race", action.clone());
        run_one(&s.state, &w, false);
        let jobs = queued(&s);
        assert_eq!(jobs.len(), 1);
        let p: serde_json::Value = serde_json::from_str(&jobs[0].params).unwrap();
        assert_eq!(p["to_engine"], "hoard");
        if n == 0 {
            assert_eq!(serde_json::to_value(&w.then[0]).unwrap(), action);
        }
        // The mode the torrent is already in is still not a graduation.
        let out = run_one(&s.state, &graduating("x", "hoard", action), false);
        assert_eq!(out["failed"], 1, "{out}");
        assert!(queued(&s).iter().all(|j| j.info_hash != kept));
    }
}

/// ⭐ What the job would refuse is refused by the pass, with the reason, and
/// queues nothing: a job that fails would be queued again at every pass.
#[test]
fn a_graduation_the_named_engine_cannot_take_is_refused_and_queues_nothing() {
    for (n, (category, engine, why)) in [
        ("films", "hoard", "already in engine hoard"),
        ("films", "nope", "no engine named"),
        ("films", "vpn1", "not of the mode of engine vpn1"),
        ("rapide", "hoard2", "not of the mode of engine hoard2"),
        ("films", "hidden", "I2P and standard engines"),
        ("nowhere", "hoard2", "unknown category"),
    ]
    .into_iter()
    .enumerate()
    {
        let s = st(&format!("grad-eng-no{n}"));
        put(&s, "hoard", "ra", "", "data");
        let w = graduating("w", "hoard", to_engine(category, engine));
        let out = run_one(&s.state, &w, false);
        assert_eq!((&out["applied"], &out["failed"]), (&0.into(), &1.into()));
        let act = s.store.lock().unwrap().workflow_activity(10).unwrap();
        let failed = act.iter().find(|a| a.outcome == "failed").unwrap();
        assert!(failed.detail.contains(why), "{engine}: {}", failed.detail);
        assert!(queued(&s).is_empty(), "{engine}");
    }
}

/// The same, for a target that has its own copy of the torrent.
#[test]
fn a_graduation_to_an_engine_that_holds_the_torrent_is_refused() {
    let s = st("grad-eng-held");
    let hash = put(&s, "hoard", "ha", "", "data");
    let ih = crate::store::hex20(&hash).unwrap();
    let target = &s.engines.get("hoard2").unwrap().manager;
    let elsewhere = s.dir.join("elsewhere");
    target
        .add_torrent_bytes(
            &torrent_bytes("ha"),
            elsewhere.to_str().unwrap(),
            true,
            true,
        )
        .unwrap();
    assert!(target.get(&ih).is_some());

    let w = graduating("w", "hoard", to_engine("films", "hoard2"));
    let out = run_one(&s.state, &w, false);
    assert_eq!(out["failed"], 1, "{out}");
    let act = s.store.lock().unwrap().workflow_activity(10).unwrap();
    assert!(act[0].detail.contains("already holds"), "{act:?}");
    assert!(queued(&s).is_empty());
}

/// A torrent whose file another one reads stays where it is, even when the
/// folder would not change: refused with the reason, and both keep serving.
#[test]
fn a_graduation_in_place_of_a_shared_file_is_refused() {
    let s = st("grad-eng-shared");
    let one = put(&s, "hoard", "sa", "films", "films");
    let dir = s.dir.join("films");
    let mut other = torrent_bytes("sa");
    let end = other.len() - 2;
    other.splice(end..end, b"6:source1:x".iter().copied());
    let two = crate::api::add_torrent_bytes(
        &s.state,
        &other,
        "films",
        dir.to_str().unwrap(),
        "",
        false,
        true,
        "hoard",
    )
    .expect("added")
    .0;
    assert_ne!(one, two);

    let w = graduating("w", "hoard", to_engine("films", "hoard2"));
    let out = run_one(&s.state, &w, false);
    assert_eq!((&out["applied"], &out["failed"]), (&0.into(), &2.into()));
    let act = s.store.lock().unwrap().workflow_activity(10).unwrap();
    assert!(act.iter().all(|a| a.detail.contains("(shared)")), "{act:?}");
    assert!(queued(&s).is_empty() && dir.join("sa").exists());
}

/// Two rules that send the torrents back to each other are bounded like any
/// other: twenty per pass each, and a torrent on its way is not asked twice.
#[test]
fn two_rules_that_undo_each_other_keep_to_the_places_of_a_pass() {
    let s = st("grad-eng-loop");
    for i in 0..rules::MAX_GRADUATIONS_PER_PASS + 5 {
        put(&s, "hoard", &format!("la{i:02}"), "films", "films");
    }
    let there = graduating("there", "hoard", to_engine("films", "hoard2"));
    let back = graduating("back", "hoard2", to_engine("films", "hoard"));

    let out = run_one(&s.state, &there, false);
    assert_eq!(out["applied"], rules::MAX_GRADUATIONS_PER_PASS);
    assert_eq!(out["capped"], true);
    assert_eq!(run_one(&s.state, &back, false)["applied"], 0);
    assert_eq!(queued(&s).len(), rules::MAX_GRADUATIONS_PER_PASS);

    assert_eq!(run_jobs(&s), rules::MAX_GRADUATIONS_PER_PASS);
    let out = run_one(&s.state, &back, false);
    assert_eq!(out["applied"], rules::MAX_GRADUATIONS_PER_PASS);
    assert_eq!(queued(&s).len(), rules::MAX_GRADUATIONS_PER_PASS);
}

/// ⭐ A graduation between two race engines that stays on the volume gives
/// nothing back: the drain must not wait for it. Under a quota, which counts
/// what one engine holds, it does; and the torrent is spoken for either way.
#[test]
fn the_drain_does_not_count_on_a_graduation_that_stays_on_the_volume() {
    let s = st("grad-eng-drain");
    let hash = put(&s, "race", "da", "", "data");
    let to = |engine: &str, category: &str| {
        crate::jobsrun::queue_graduation(
            &s.state,
            &hash,
            "da",
            "race",
            engine,
            category,
            s.dir.join(category).to_str().unwrap(),
            SIZE as i64,
        )
        .expect("queued")
    };
    let volume = |quota: Option<u64>| {
        crate::volumes::Volume::measure(
            "v".into(),
            crate::volumes::device_of_nearest(&s.dir).unwrap(),
            (90_000, 100_000, 10_000),
            quota,
            90_000,
            0,
            1,
            crate::volumes::Policy {
                enabled: true,
                high: 90,
                low: 80,
                inherited: true,
            },
        )
    };
    let leaving = |quota| crate::jobsrun::leaving(&s.state, &volume(quota), "race").unwrap();

    let job = to("vpn1", "rapide");
    let l = leaving(None);
    assert_eq!((l.bytes, l.counted.len()), (0, 0), "nothing is freed");
    assert!(
        l.hashes.contains(&hash),
        "but it is not the drain's to take"
    );
    assert_eq!(leaving(Some(100_000)).bytes, SIZE);

    // To the hoard engine, as the drain itself sends them: counted as before.
    s.store.lock().unwrap().job_finish(&job, "").unwrap();
    to("hoard", "films");
    assert_eq!(leaving(None).bytes, SIZE);
}
