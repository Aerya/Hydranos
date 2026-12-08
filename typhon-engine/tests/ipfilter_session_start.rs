//! A ban can arrive after handshake admission and before the session loop.
//! Separate test binary: the installed filter is process-global.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio_util::codec::Framed;
use typhon_engine::crypto::stream::CryptoStream;
use typhon_engine::disk::DiskManager;
use typhon_engine::ipfilter;
use typhon_engine::peer::{session, transport::PeerTransport};
use typhon_engine::torrent::meta::{TorrentMeta, TorrentState};
use typhon_engine::wire::codec::BtCodec;

struct ResetFilter;
impl Drop for ResetFilter {
    fn drop(&mut self) {
        ipfilter::install(None);
    }
}

#[tokio::test]
async fn a_ban_installed_after_admission_is_checked_on_the_first_session_turn() {
    let _reset_filter = ResetFilter;
    ipfilter::install(None);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let dial = tokio::spawn(TcpStream::connect(address));
    let (ours, peer_addr) = listener.accept().await.unwrap();
    let _peer = dial.await.unwrap().unwrap();

    // Admission has succeeded, just as when the handshake has finished. The
    // filter changes before run() reaches its loop, not after its first turn.
    assert!(!ipfilter::blocked(peer_addr.ip()));
    ipfilter::install(Some(ipfilter::IpFilter::parse("127.0.0.1").0));
    let dropped_before = ipfilter::DROPPED.load(Ordering::Relaxed);
    let torrent = Arc::new(TorrentState::new(
        TorrentMeta::default(),
        PathBuf::from("/tmp"),
        true,
    ));
    let framed = Framed::new(
        CryptoStream::plain(PeerTransport::Tcp(ours)),
        BtCodec::new(),
    );
    let mut task = tokio::spawn(session::run(
        framed,
        peer_addr,
        torrent.clone(),
        Arc::new(DiskManager::new(16)),
        *b"-TY4R00-aaaaaaaaaaaa",
        *b"-qB5220-bbbbbbbbbbbb",
        false,
        false,
        false,
        None,
        0,
        false,
    ));
    let completed = tokio::time::timeout(Duration::from_secs(2), &mut task).await;
    if completed.is_err() {
        task.abort();
        let _ = task.await;
        panic!("the session kept a peer blocked before its first loop turn");
    }
    completed.unwrap().unwrap();
    assert_eq!(torrent.peers_connected.load(Ordering::Relaxed), 0);
    assert!(ipfilter::DROPPED.load(Ordering::Relaxed) > dropped_before);
}
