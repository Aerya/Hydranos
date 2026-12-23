//! What a move or a graduation must never lose, whatever happens around it
//! while the files travel: a volume that is not there, another torrent added
//! on the same files, a torrent started again, a removal, a crash.

use super::*;
use crate::api::testing::{state_from, TestState};
use std::path::{Path, PathBuf};
use typhon_engine::torrent::meta::InfoHash;

const LEN: usize = 16384;
const KINDS: [&str; 2] = ["move_data", "graduate"];

/// `pair/a` and `pair/b`, one piece each. `fill` makes other pieces, `source`
/// another info hash over the same ones.
fn blob(fill: &str, source: &str) -> Vec<u8> {
    let list: String = ["a", "b"]
        .iter()
        .map(|n| format!("d6:lengthi{LEN}e4:pathl1:{n}ee"))
        .collect();
    let info = format!(
        "d5:filesl{list}e4:name4:pair12:piece lengthi{LEN}e6:pieces40:{}6:source{}:{source}e",
        fill.repeat(40),
        source.len()
    );
    let announce = "https://tracker.example/announce";
    format!("d8:announce{}:{announce}4:info{info}e", announce.len()).into_bytes()
}

/// Run `f` for a move and for a graduation, both even when the first fails.
fn each(f: impl Fn(&str)) {
    let failed: Vec<&str> = KINDS
        .into_iter()
        .filter(|kind| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(kind))).is_err())
        .collect();
    assert!(failed.is_empty(), "failed for {failed:?}");
}

/// The thread copies instead of renaming, until this is dropped.
struct Copying;
impl Copying {
    fn on() -> Self {
        crate::jobs::FORCE_COPY.with(|c| c.set(true));
        Copying
    }
}
impl Drop for Copying {
    fn drop(&mut self) {
        crate::jobs::FORCE_COPY.with(|c| c.set(false));
    }
}

struct World {
    s: TestState,
    ih: InfoHash,
    hash: String,
    src: PathBuf,
    dst: PathBuf,
    job: crate::store::Job,
}

/// The torrent stopped in `race`, `pair/a` full of 1 and `pair/b` full of 2
/// in `src`, and its job claimed. `complete`: in seed mode; otherwise it holds
/// the pieces of `held`, a bitfield.
fn world(tag: &str, kind: &str, complete: bool, held: &[u8]) -> World {
    let s = state_from(&format!("loss-{tag}-{kind}"), "");
    let dst = s.dir.join("elsewhere");
    world_to(s, kind, complete, held, dst)
}

fn world_to(s: TestState, kind: &str, complete: bool, held: &[u8], dst: PathBuf) -> World {
    let src = s.dir.join("race-data");
    std::fs::create_dir_all(src.join("pair")).unwrap();
    std::fs::write(src.join("pair/a"), vec![1u8; LEN]).unwrap();
    std::fs::write(src.join("pair/b"), vec![2u8; LEN]).unwrap();
    let bytes = blob("G", "one");
    let root = src.display().to_string();
    let race = &s.state.engines.get("race").unwrap().manager;
    let (ih, _) = race
        .add_torrent_bytes(&bytes, &root, true, complete)
        .expect("added");
    if !held.is_empty() {
        let t = race.get(&ih).unwrap();
        t.picker
            .get()
            .expect("an incomplete torrent picks")
            .lock()
            .unwrap()
            .import_bitfield(held);
    }
    let hash = typhon_engine::torrent::hex_encode(&ih);
    let to = dst.display().to_string();
    let params = serde_json::json!({
        "engine": "race", "category": "",
        "from_engine": "race", "to_engine": "hoard", "to_category": "",
        "save_path": to,
    })
    .to_string();
    let job = {
        let store = s.state.store.lock().unwrap();
        store
            .insert_torrent(&hash, "race", &bytes, &root, "", 0.0, true, "")
            .unwrap();
        store
            .create_job(kind, &hash, &params, 2 * LEN as i64)
            .unwrap();
        store.claim_next_job().expect("claimed")
    };
    World {
        s,
        ih,
        hash,
        src,
        dst,
        job,
    }
}

impl World {
    fn run(&self) -> Result<(), String> {
        run_job(&self.s.state, &self.job)
    }

    /// Stop the job where a crash would, then claim it again as a restart does.
    fn crash(&mut self) {
        STOP_AFTER_LEAVING_SOURCE.with(|c| c.set(true));
        self.run().expect_err("stopped where a crash would");
        let store = self.s.state.store.lock().unwrap();
        assert_eq!(store.requeue_running_jobs(), 1);
        self.job = store.claim_next_job().expect("claimed again");
    }

    fn held_at(&self, engine: &str) -> Option<PathBuf> {
        let t = self
            .s
            .state
            .engines
            .get(engine)
            .unwrap()
            .manager
            .get(&self.ih)?;
        let p = t.save_path.read().clone();
        Some(p)
    }

    /// The torrent is in `race`, at the source, and so says its row.
    fn back_at_the_source(&self, why: &str) {
        assert_eq!(self.held_at("race").as_ref(), Some(&self.src), "{why}");
        assert_eq!(self.held_at("hoard"), None, "{why}");
        assert!(row_at(&self.s, &self.hash, "race", &self.src), "{why}");
    }
}

fn is(p: PathBuf, n: u8) -> bool {
    std::fs::read(p).is_ok_and(|b| b == vec![n; LEN])
}

/// The row of `hash` in `session` names the folder `at`.
fn row_at(s: &TestState, hash: &str, session: &str, at: &Path) -> bool {
    s.state
        .store
        .lock()
        .unwrap()
        .rows_by_save_path(
            &[at.display().to_string()],
            "__no_such_root__",
            std::path::MAIN_SEPARATOR,
        )
        .unwrap()
        .contains(&(hash.to_string(), session.to_string()))
}

/// Add a cross-seed of the world's torrent -- the same files, another info
/// hash -- at `root`, trusted complete.
fn add_cross_seed(state: &AppState, root: &Path) -> String {
    crate::api::add_torrent_bytes(
        state,
        &blob("G", "two"),
        "",
        &root.display().to_string(),
        "",
        true,
        true,
        "race",
    )
    .expect("cross-seed added")
    .0
}

/// ⭐ A complete torrent whose files are not at the source -- its volume is not
/// mounted -- does not move: it would arrive "complete" with nothing.
#[test]
fn a_torrent_whose_files_are_absent_does_not_move() {
    each(|kind| {
        let w = world("absent", kind, true, &[]);
        std::fs::rename(&w.src, w.s.dir.join("unmounted")).unwrap();

        let err = w.run().expect_err("nothing to move");

        assert!(err.contains("nothing was moved"), "{kind}: {err}");
        w.back_at_the_source(kind);
        assert!(!w.dst.exists(), "{kind}");
    });
}

/// A file that was never downloaded is still not one to wait for.
#[test]
fn a_torrent_moves_without_the_file_it_never_had() {
    each(|kind| {
        let w = world("never-had", kind, false, &[0x80]);
        std::fs::remove_file(w.src.join("pair/b")).unwrap();
        w.run().expect("moved");
        assert!(is(w.dst.join("pair/a"), 1), "{kind}");
        assert!(!w.src.join("pair/a").exists(), "{kind}");
    });
}

/// ⭐ The same found out by a graduation picked up after a crash: the file is
/// at neither place, the torrent goes back and says which.
#[test]
fn a_resumed_graduation_stops_on_a_file_it_had_and_that_is_nowhere() {
    let mut w = world("lost", "graduate", true, &[]);
    w.crash();
    std::fs::remove_file(w.src.join("pair/b")).unwrap();

    let err = w.run().expect_err("a file is lost");

    assert!(err.contains("is lost"), "{err}");
    assert!(
        err.contains(&w.src.join("pair").join("b").display().to_string()),
        "{err}"
    );
    w.back_at_the_source(&err);
    assert!(is(w.src.join("pair/a"), 1));
}

/// ⭐ A cross-seed added on the source files while they are copied keeps them.
#[test]
fn a_cross_seed_added_while_the_files_are_copied_keeps_them() {
    each(|kind| {
        let w = world("cross", kind, true, &[]);
        let _copying = Copying::on();
        let src = w.src.clone();
        let add: Meanwhile = Box::new(move |s| {
            add_cross_seed(s, &src);
        });
        if kind == "graduate" {
            AFTER_LEAVING.with(|c| c.replace(Some(add)));
        } else {
            AFTER_FIRST_FILE.with(|c| c.replace(Some(add)));
        }

        let said = w.run();

        assert!(
            is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2),
            "{kind}: the cross-seed lost its files: {said:?}"
        );
        assert!(said.is_err(), "{kind}: given up, not half done");
        w.back_at_the_source(kind);
        assert!(
            !w.dst.join("pair/a").exists() && !w.dst.join("pair/b").exists(),
            "{kind}: the copies were removed"
        );
    });
}

/// The same when the files are renamed rather than copied.
#[test]
fn a_cross_seed_added_before_the_files_are_renamed_keeps_them() {
    let w = world("cross-rename", "graduate", true, &[]);
    let src = w.src.clone();
    AFTER_LEAVING.with(|c| {
        c.replace(Some(Box::new(move |s: &AppState| {
            add_cross_seed(s, &src);
        })))
    });
    let said = w.run();
    assert!(
        is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2),
        "the cross-seed lost its files: {said:?}"
    );
}

/// The same when it was added while the job was stopped by a crash.
#[test]
fn a_cross_seed_added_during_an_interruption_keeps_its_files() {
    each(|kind| {
        let mut w = world("cross-crash", kind, true, &[]);
        w.crash();
        add_cross_seed(&w.s.state, &w.src);

        let said = w.run();

        assert!(
            is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2),
            "{kind}: the cross-seed lost its files: {said:?}"
        );
        w.back_at_the_source(kind);
    });
}

/// ⭐ Moving one copy of a torrent leaves the path of its other copies alone,
/// and a cross-seed reading the other copy's files still spares them.
#[test]
fn moving_one_copy_leaves_the_path_of_the_others() {
    for (kind, crash) in [
        ("move_data", false),
        ("move_data", true),
        ("graduate", false),
    ] {
        let mut w = world(&format!("copies-{crash}"), kind, true, &[]);
        // The copy that stays: a graduation needs `hoard` free, so there it
        // is only a row.
        let other = w.s.dir.join("other-data");
        let session = if kind == "graduate" { "other" } else { "hoard" };
        std::fs::create_dir_all(other.join("pair")).unwrap();
        std::fs::write(other.join("pair/a"), vec![1u8; LEN]).unwrap();
        std::fs::write(other.join("pair/b"), vec![2u8; LEN]).unwrap();
        let root = other.display().to_string();
        if session == "hoard" {
            let hoard = w.s.state.engines.get("hoard").unwrap();
            hoard
                .manager
                .add_torrent_bytes(&blob("G", "one"), &root, true, true)
                .expect("second copy");
        }
        w.s.state
            .store
            .lock()
            .unwrap()
            .insert_torrent(
                &w.hash,
                session,
                &blob("G", "one"),
                &root,
                "",
                0.0,
                true,
                "",
            )
            .unwrap();
        if crash {
            w.crash();
        }

        w.run().expect("moved");

        let moved = if kind == "graduate" { "hoard" } else { "race" };
        assert!(row_at(&w.s, &w.hash, moved, &w.dst), "{kind} {crash}");
        assert!(
            row_at(&w.s, &w.hash, session, &other),
            "{kind} {crash}: the other copy's row lost its path"
        );
        if session == "hoard" {
            let cross = add_cross_seed(&w.s.state, &other);
            crate::api::remove_one_torrent(&w.s.state, &cross, &["race".into()], "race", true)
                .expect("cross-seed removed");
            assert!(
                is(other.join("pair/a"), 1) && is(other.join("pair/b"), 2),
                "{crash}: the other copy lost its files"
            );
        }
    }
}

/// ⭐ A torrent started again while its files are copied may have written a
/// piece behind the copy: the piece is never claimed at a place without it.
#[test]
fn a_piece_fetched_behind_the_copy_is_not_lost() {
    let w = world("restarted", "move_data", false, &[]);
    let _copying = Copying::on();
    let (ih, src) = (w.ih, w.src.clone());
    AFTER_FIRST_FILE.with(|c| {
        c.replace(Some(Box::new(move |s: &AppState| {
            let race = &s.engines.get("race").unwrap().manager;
            let t = race.get(&ih).unwrap();
            t.is_paused
                .store(false, std::sync::atomic::Ordering::Relaxed);
            std::fs::write(src.join("pair/a"), vec![9u8; LEN]).unwrap();
            let picker = t.picker.get().unwrap();
            picker.lock().unwrap().import_bitfield(&[0x80]);
        })))
    });

    let said = w.run();

    let race = &w.s.state.engines.get("race").unwrap().manager;
    let at = race.get(&w.ih).unwrap().save_path.read().clone();
    assert!(
        is(at.join("pair/a"), 9),
        "the torrent claims piece 0 at {} and its bytes are not there: {said:?}",
        at.display()
    );
    assert!(said.is_err());
    assert!(!w.dst.join("pair/a").exists(), "the copy was removed");
    assert!(is(w.src.join("pair/b"), 2));
}

/// ⭐ A move to another spelling of the folder the torrent is in, picked up
/// after a crash, does not delete the only file there is.
#[cfg(unix)]
#[test]
fn a_resumed_move_to_the_same_folder_by_another_name_keeps_the_files() {
    each(|kind| {
        let s = state_from(&format!("loss-alias-{kind}"), "");
        let alias = s.dir.join("alias");
        std::os::unix::fs::symlink(s.dir.join("race-data"), &alias).unwrap();
        let mut w = world_to(s, kind, true, &[], alias);
        w.crash();

        let said = w.run();

        assert!(
            is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2),
            "{kind}: the only files were deleted: {said:?}"
        );
    });
}

/// ⭐ Another torrent with the same names and other bytes, added at the source
/// while the files travel, does not get to write into them.
#[test]
fn a_torrent_added_over_the_files_in_transit_is_set_apart() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    let w = world("over", "graduate", true, &[]);
    let src = w.src.clone();
    AFTER_LEAVING.with(|c| {
        c.replace(Some(Box::new(move |s: &AppState| {
            crate::api::add_torrent_bytes(
                s,
                &blob("H", "other"),
                "",
                &src.display().to_string(),
                "",
                true,
                false,
                "race",
            )
            .expect("added");
        })))
    });

    let said = w.run();

    let meta = typhon_engine::torrent::metainfo::parse_torrent_bytes(&blob("H", "other")).unwrap();
    let race = &w.s.state.engines.get("race").unwrap().manager;
    let theirs = race.get(&meta.info_hash).expect("held");
    assert_ne!(
        *theirs.save_path.read(),
        w.src,
        "it writes into the files being moved: {said:?}"
    );
    said.expect("graduated");
    assert!(is(w.dst.join("pair/a"), 1) && is(w.dst.join("pair/b"), 2));
}

/// ⭐ Putting files back never replaces one that appeared at the source since.
#[test]
fn putting_files_back_keeps_one_that_appeared_at_the_source() {
    each(|kind| {
        let w = world("put-back", kind, true, &[]);
        let (src, dst) = (w.src.clone(), w.dst.clone());
        let refuse = kind == "graduate";
        AFTER_FIRST_FILE.with(|c| {
            c.replace(Some(Box::new(move |_: &AppState| {
                std::fs::write(src.join("pair/a"), b"somebody else's a").unwrap();
                if !refuse {
                    std::fs::write(dst.join("pair/b"), b"in the way").unwrap();
                }
            })))
        });
        REFUSE_ADOPTION.with(|c| c.set(refuse));

        let err = w.run().expect_err("undone");

        assert_eq!(
            std::fs::read(w.src.join("pair/a")).unwrap(),
            b"somebody else's a",
            "{kind}: {err}"
        );
        assert!(is(w.dst.join("pair/a"), 1), "{kind}: kept where it is");
        assert!(
            err.contains(&w.src.join("pair").join("a").display().to_string())
                || err.contains(&w.dst.join("pair").join("a").display().to_string()),
            "{kind}: the file left behind is named: {err}"
        );
    });
}

/// ⭐ A torrent removed while its files travel is not acknowledged as removed
/// and then back without a row: the removal is refused, the move finishes.
#[test]
fn a_removal_while_the_files_travel_is_refused() {
    let w = world("removed", "graduate", true, &[]);
    let answer = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (heard, hash) = (answer.clone(), w.hash.clone());
    AFTER_LEAVING.with(|c| {
        c.replace(Some(Box::new(move |s: &AppState| {
            let r = crate::api::remove_one_torrent(s, &hash, &["race".into()], "", false);
            heard.replace(Some(r));
        })))
    });

    let said = w.run();

    let answer = answer.take().expect("asked");
    let listed =
        !w.s.state
            .store
            .lock()
            .unwrap()
            .sessions_of(&w.hash)
            .is_empty();
    assert!(
        listed || w.held_at("hoard").is_none(),
        "it seeds without a row: {answer:?}, {said:?}"
    );
    assert!(answer.is_err(), "removed, it says, and it is not");
    said.expect("graduated");
    assert!(row_at(&w.s, &w.hash, "hoard", &w.dst));
    // Once it has landed, it goes like any other.
    crate::api::remove_one_torrent(&w.s.state, &w.hash, &["hoard".into()], "", false)
        .expect("removed");
}

/// ⭐ A file at the destination under the name of one not downloaded yet is
/// somebody's: the first piece of it would be written over it.
#[test]
fn a_file_at_the_place_of_one_not_downloaded_yet_refuses_the_move() {
    each(|kind| {
        let w = world("occupied", kind, false, &[0x80]);
        std::fs::remove_file(w.src.join("pair/b")).unwrap();
        std::fs::create_dir_all(w.dst.join("pair")).unwrap();
        std::fs::write(w.dst.join("pair/b"), b"somebody else's b").unwrap();

        let t =
            w.s.state
                .engines
                .get("race")
                .unwrap()
                .manager
                .get(&w.ih)
                .unwrap();
        assert_eq!(
            plan_move(&t, &w.dst).refusal().map(|r| r.0),
            Some("destination_taken"),
            "{kind}"
        );
        w.run().expect_err("refused");
        w.back_at_the_source(kind);
        assert!(is(w.src.join("pair/a"), 1), "{kind}");
    });
}

/// The same when it appeared while the job was stopped: it is neither taken
/// for the torrent's nor carried into its folder.
#[test]
fn a_file_that_appeared_for_one_not_downloaded_yet_stays_where_it_is() {
    each(|kind| {
        let mut w = world("appeared", kind, false, &[0x80]);
        std::fs::remove_file(w.src.join("pair/b")).unwrap();
        w.crash();
        std::fs::create_dir_all(w.dst.join("pair")).unwrap();
        std::fs::write(w.dst.join("pair/b"), b"somebody else's b").unwrap();

        let err = w.run().expect_err("given up");

        assert_eq!(
            std::fs::read(w.dst.join("pair/b")).unwrap(),
            b"somebody else's b",
            "{kind}: {err}"
        );
        assert!(!w.src.join("pair/b").exists(), "{kind}: {err}");
        w.back_at_the_source(kind);
        assert!(is(w.src.join("pair/a"), 1), "{kind}");
    });
}

/// A graduation stopped by an earlier version is finished: its first file is
/// only at the destination, the second cut short there.
#[test]
fn a_graduation_an_earlier_version_left_halfway_is_finished() {
    let mut w = world("older", "graduate", true, &[]);
    w.crash();
    let mut p: serde_json::Value = serde_json::from_str(&w.job.params).unwrap();
    let record = p["record"].clone();
    p = serde_json::json!({
        "from_engine": "race", "to_engine": "hoard", "to_category": "",
        "save_path": p["save_path"], "record": record,
    });
    w.job.params = p.to_string();
    std::fs::create_dir_all(w.dst.join("pair")).unwrap();
    std::fs::rename(w.src.join("pair/a"), w.dst.join("pair/a")).unwrap();
    std::fs::write(w.dst.join("pair/b"), vec![2u8; 100]).unwrap();
    let _copying = Copying::on();

    w.run().expect("finished");

    assert!(is(w.dst.join("pair/a"), 1) && is(w.dst.join("pair/b"), 2));
    assert!(!w.src.join("pair/b").exists());
    assert_eq!(w.held_at("hoard").as_ref(), Some(&w.dst));
    assert!(row_at(&w.s, &w.hash, "hoard", &w.dst));
}

/// A job stopped halfway still speaks for its torrent from the start of the
/// next process, before its turn comes, and no longer once it is cancelled.
#[test]
fn an_interrupted_move_speaks_for_its_torrent_until_it_is_cancelled() {
    each(|kind| {
        let mut w = world("waiting", kind, true, &[]);
        w.crash();
        let state = &w.s.state;
        assert_eq!(state.store.lock().unwrap().requeue_running_jobs(), 1);
        resume_transit(state);

        let remove = || crate::api::remove_one_torrent(state, &w.hash, &["race".into()], "", false);
        remove().expect_err("its files are being moved");
        assert!(row_at(&w.s, &w.hash, "race", &w.src), "{kind}");

        state.store.lock().unwrap().cancel_job(&w.job.id);
        remove().expect("nothing moves it any more");
    });
}

/// ⭐ The same torrent of other bytes, added by another path to the folder the
/// files are leaving: both lots together see it.
#[cfg(unix)]
#[test]
fn a_torrent_added_by_another_path_over_the_files_in_transit_is_set_apart() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    let w = world("over-alias", "graduate", true, &[]);
    let alias = w.s.dir.join("alias");
    std::os::unix::fs::symlink(&w.src, &alias).unwrap();
    let at = alias.display().to_string();
    AFTER_LEAVING.with(|c| {
        c.replace(Some(Box::new(move |s: &AppState| {
            let other = blob("H", "other");
            crate::api::add_torrent_bytes(s, &other, "", &at, "", true, false, "race")
                .expect("added");
        })))
    });

    let said = w.run();

    let meta = typhon_engine::torrent::metainfo::parse_torrent_bytes(&blob("H", "other")).unwrap();
    let race = &w.s.state.engines.get("race").unwrap().manager;
    let theirs = race.get(&meta.info_hash).expect("held");
    assert_ne!(*theirs.save_path.read(), alias, "not set apart: {said:?}");
    said.expect("graduated");
    assert!(is(w.dst.join("pair/a"), 1) && is(w.dst.join("pair/b"), 2));
}

/// Add a torrent of the same names and other bytes at `root`, to download.
fn add_other_bytes(state: &AppState, root: &Path) {
    crate::api::add_torrent_bytes(
        state,
        &blob("H", "other"),
        "",
        &root.display().to_string(),
        "",
        true,
        false,
        "race",
    )
    .expect("added");
}

/// ⭐ A torrent of the same names added at the destination while the files are
/// copied writes over the copies: the originals stay, and its files too.
#[test]
fn a_torrent_added_at_the_destination_during_the_copy_leaves_the_originals() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    each(|kind| {
        let w = world("dest", kind, true, &[]);
        let _copying = Copying::on();
        let dst = w.dst.clone();
        AFTER_FIRST_FILE.with(|c| {
            c.replace(Some(Box::new(move |s: &AppState| {
                add_other_bytes(s, &dst);
                std::fs::write(dst.join("pair/a"), vec![7u8; LEN]).unwrap();
            })))
        });

        let said = w.run();

        assert!(
            is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2),
            "{kind}: the originals went: {said:?}"
        );
        said.expect_err("given up");
        w.back_at_the_source(kind);
        assert!(is(w.dst.join("pair/a"), 7), "{kind}: the other one's file");
    });
}

/// The same when it was added while the job was stopped by a crash.
#[test]
fn a_torrent_added_at_the_destination_during_an_interruption_leaves_the_originals() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    each(|kind| {
        let mut w = world("dest-crash", kind, true, &[]);
        let _copying = Copying::on();
        w.crash();
        add_other_bytes(&w.s.state, &w.dst);

        let said = w.run();

        assert!(
            is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2),
            "{kind}: the originals went: {said:?}"
        );
        said.expect_err("given up");
        w.back_at_the_source(kind);
    });
}

/// A cross-seed of the very same bytes at the destination is no reason to give
/// up: the two share the files.
#[test]
fn a_cross_seed_added_at_the_destination_shares_the_files() {
    each(|kind| {
        let w = world("dest-same", kind, true, &[]);
        let _copying = Copying::on();
        let dst = w.dst.clone();
        AFTER_FIRST_FILE.with(|c| {
            c.replace(Some(Box::new(move |s: &AppState| {
                add_cross_seed(s, &dst);
            })))
        });
        w.run().expect("moved");
        assert!(is(w.dst.join("pair/a"), 1) && is(w.dst.join("pair/b"), 2));
        assert!(!w.src.join("pair/a").exists(), "{kind}");
    });
}

/// ⭐ A graduation cancelled across a restart takes away what it had copied
/// before it, whole or cut short: left there, it refused the next one.
#[test]
fn a_graduation_cancelled_across_a_restart_leaves_no_copy() {
    let mut w = world("cancel-restart", "graduate", true, &[]);
    let _copying = Copying::on();
    w.crash();
    std::fs::create_dir_all(w.dst.join("pair")).unwrap();
    std::fs::write(w.dst.join("pair/a"), vec![1u8; LEN]).unwrap();
    std::fs::write(w.dst.join("pair/b"), vec![2u8; LEN / 2]).unwrap();
    w.s.state.store.lock().unwrap().cancel_job(&w.job.id);

    let said = w.run().expect_err("cancelled");

    assert!(said.starts_with("cancelled"), "{said}");
    assert!(
        !w.dst.join("pair/a").exists() && !w.dst.join("pair/b").exists(),
        "copies left behind: {said}"
    );
    w.back_at_the_source(&said);
    assert!(is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2));
}

/// ⭐ A move given up after a restart leaves its copies to a cross-seed added
/// on them meanwhile.
#[test]
fn a_move_given_up_after_a_restart_leaves_the_copies_a_cross_seed_reads() {
    each(|kind| {
        let mut w = world("undo-shared", kind, true, &[]);
        let _copying = Copying::on();
        w.crash();
        std::fs::create_dir_all(w.dst.join("pair")).unwrap();
        for f in ["pair/a", "pair/b"] {
            std::fs::copy(w.src.join(f), w.dst.join(f)).unwrap();
        }
        add_cross_seed(&w.s.state, &w.dst);
        // A third one reads the originals: the move cannot end.
        crate::api::add_torrent_bytes(
            &w.s.state,
            &blob("G", "three"),
            "",
            &w.src.display().to_string(),
            "",
            true,
            true,
            "race",
        )
        .expect("added");

        w.run().expect_err("given up");

        assert!(
            is(w.dst.join("pair/a"), 1) && is(w.dst.join("pair/b"), 2),
            "{kind}: the cross-seed lost its files"
        );
        assert!(is(w.src.join("pair/a"), 1) && is(w.src.join("pair/b"), 2));
        w.back_at_the_source(kind);
    });
}
