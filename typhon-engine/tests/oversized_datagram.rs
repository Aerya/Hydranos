//! A datagram longer than the read buffer does not stop a UDP socket's reader.
//!
//! Windows answers it with an error (WSAEMSGSIZE) where other systems cut it:
//! there, one such datagram used to end the reader. Elsewhere these tests are
//! only a check that nothing changes.

#![cfg(not(target_os = "macos"))] // which refuses to send one this long

use std::net::SocketAddr;
use std::time::Duration;

use librqbit_dht::{DhtConfig, DhtState};
use librqbit_utp::UtpSocketUdp;

/// Longer than both read buffers (16384 bytes).
const OVERSIZED: usize = 20_000;

async fn send_oversized(to: SocketAddr) -> tokio::net::UdpSocket {
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    for _ in 0..3 {
        sock.send_to(&vec![0u8; OVERSIZED], to).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    sock
}

#[tokio::test]
async fn an_oversized_datagram_does_not_stop_utp() {
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let server = UtpSocketUdp::new_udp(any).await.unwrap();
    let client = UtpSocketUdp::new_udp(any).await.unwrap();
    let addr = server.bind_addr();
    let _sock = send_oversized(addr).await;

    let accepted = tokio::spawn(async move { server.accept().await.is_ok() });
    let connected = tokio::time::timeout(Duration::from_secs(10), client.connect(addr)).await;
    assert!(
        matches!(connected, Ok(Ok(_))),
        "the uTP socket no longer answers"
    );
    assert!(accepted.await.unwrap());
}

#[tokio::test]
async fn an_oversized_datagram_does_not_stop_the_dht() {
    let dht = DhtState::with_config(DhtConfig {
        listen_addr: Some("127.0.0.1:0".parse().unwrap()),
        // Nobody answers there, and the node goes on trying: with no address
        // at all it would stop.
        bootstrap_addrs: Some(vec!["127.0.0.1:9".into()]),
        ..Default::default()
    })
    .await
    .unwrap();
    let addr = dht.listen_addr();
    let sock = send_oversized(addr).await;

    let ping = b"d1:ad2:id20:abcdefghij0123456789e1:q4:ping1:t2:aa1:y1:qe";
    let mut buf = [0u8; 2048];
    for _ in 0..5 {
        sock.send_to(ping, addr).await.unwrap();
        if tokio::time::timeout(Duration::from_secs(1), sock.recv_from(&mut buf))
            .await
            .is_ok_and(|r| r.is_ok())
        {
            return;
        }
    }
    panic!("the DHT socket no longer answers a ping");
}
