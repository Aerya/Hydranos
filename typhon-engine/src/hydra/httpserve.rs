//! The API's HTTP server: what accepts a connection and hands its requests to
//! the router.

use std::future::Future;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};

/// How long a connection may take to send a request's headers, and how many
/// connections the API serves at once.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub header_timeout: Duration,
    pub max_connections: usize,
    /// How long a request body may stay silent between two reads.
    pub body_idle_timeout: Duration,
    /// Grace before a body must have started keeping up the minimum rate.
    pub body_grace: Duration,
    /// Minimum average bytes/second a body must sustain; below it, it is cut.
    /// No fixed total, so a large body uploads for as long as it keeps up.
    pub body_min_rate: u64,
    /// How long a response may make no progress at all: the client takes none
    /// of the bytes that are waiting for it. A response with nothing to send (a
    /// quiet event stream) is not waiting, and is never cut.
    pub write_stall_timeout: Duration,
    /// Connections one address (an IPv6 /64) may hold at once.
    pub max_per_source: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            header_timeout: Duration::from_secs(30),
            max_connections: 1024,
            // A body may stay silent up to a minute between reads, and must
            // otherwise keep up at least 1 KiB/s on average. No fixed total:
            // a route that raises the body limit to gigabytes (the Transmission
            // config import, 4 GiB) uploads for as long as it keeps sending,
            // even over a slow link, while a drip under the rate is still cut.
            body_idle_timeout: Duration::from_secs(60),
            body_grace: Duration::from_secs(60),
            body_min_rate: 1024,
            // Long enough for a download paused by its user: an export of the
            // library cannot be resumed, it starts over.
            write_stall_timeout: Duration::from_secs(600),
            // Half: a reverse proxy, which is one address for all its users,
            // keeps far more than a household needs, and one machine cannot
            // take every place.
            max_per_source: 512,
        }
    }
}

/// The body of a request, ended with an error once it has been silent for
/// `idle`, or has arrived below `min_rate` for longer than `grace`: a client
/// that declares a body and withholds or drips it would otherwise hold its
/// connection slot for good.
fn timed_body(
    body: hyper::body::Incoming,
    idle: Duration,
    grace: Duration,
    min_rate: u64,
) -> axum::body::Body {
    use futures::StreamExt;
    let stream = axum::body::Body::new(body).into_data_stream();
    let rate = min_rate.max(1) as f64;
    // The most credit a body can hold: what came early does not count for later
    // beyond that.
    let most = grace.max(idle);
    // State: the stream, and how long this body may still keep us waiting.
    let timed = futures::stream::unfold((stream, grace), move |(mut st, credit)| async move {
        // The time spent waiting for the client is taken from the credit, and
        // each byte gives some back: a body that keeps up `min_rate` is never
        // cut, however large it is, while one that drips below the rate runs
        // out and is cut. No fixed ceiling, so a multi-gigabyte upload over a
        // slow link succeeds. The time the handler takes is not counted.
        let asked = tokio::time::Instant::now();
        match tokio::time::timeout(idle.min(credit), st.next()).await {
            Ok(None) => None,
            Ok(Some(Ok(bytes))) => {
                let earned = Duration::from_secs_f64(bytes.len() as f64 / rate);
                let credit = (credit.saturating_sub(asked.elapsed()) + earned).min(most);
                Some((Ok(bytes), (st, credit)))
            }
            Ok(Some(Err(e))) => Some((Err(std::io::Error::other(e)), (st, credit))),
            Err(_) => Some((
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "request body timed out",
                )),
                // Nothing follows an error: end the stream there.
                (st, credit),
            )),
        }
    });
    // Stop after the first error.
    let mut failed = false;
    axum::body::Body::from_stream(timed.take_while(move |r| {
        let keep = !failed;
        failed = r.is_err();
        std::future::ready(keep)
    }))
}

/// A client's socket, whose writes fail once the client has taken nothing for
/// `limit` while bytes were waiting for it: a response nobody reads would
/// otherwise hold its connection slot for good. The clock runs only while a
/// write is refused for lack of room, so a stream with nothing to say is never
/// cut, and any progress starts it again, so a slow reader is not either.
struct StallGuard {
    io: tokio::net::TcpStream,
    limit: Duration,
    /// Running while a write waits for room.
    waiting: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    /// What the client had not taken when `waiting` was started.
    untaken: Option<u64>,
}

impl StallGuard {
    fn new(io: tokio::net::TcpStream, limit: Duration) -> Self {
        StallGuard {
            io,
            limit,
            waiting: None,
            untaken: None,
        }
    }

    /// Bytes the kernel holds that the client has not acknowledged. The room
    /// for a new write appears only once a good part of the send buffer (up to
    /// megabytes) has drained, which a slow link can take minutes to do: this
    /// is what tells a slow reader from one that stopped. `None` where the
    /// system does not say; the clock then decides alone.
    fn untaken(&self) -> Option<u64> {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let mut n: libc::c_int = 0;
            // SAFETY: the descriptor is open for as long as `io` lives, and
            // TIOCOUTQ writes one int at the address given.
            let r = unsafe { libc::ioctl(self.io.as_raw_fd(), libc::TIOCOUTQ, &mut n) };
            (r == 0).then_some(u64::try_from(n).unwrap_or(0))
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    /// A write just found no room: pending until there is, or an error once the
    /// client has taken nothing for `limit`.
    fn stalled<T>(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<T>> {
        use std::task::Poll;
        loop {
            let Some(wait) = self.waiting.as_mut() else {
                self.untaken = self.untaken();
                self.waiting = Some(Box::pin(tokio::time::sleep(self.limit)));
                continue;
            };
            if wait.as_mut().poll(cx).is_pending() {
                return Poll::Pending;
            }
            let moved = match (self.untaken, self.untaken()) {
                (Some(before), Some(now)) => now < before,
                _ => false,
            };
            if !moved {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the client stopped reading the response",
                )));
            }
            self.waiting = None;
        }
    }

    /// The outcome of a write, with the clock kept accordingly.
    fn timed<T>(
        &mut self,
        cx: &mut std::task::Context<'_>,
        wrote: std::task::Poll<std::io::Result<T>>,
    ) -> std::task::Poll<std::io::Result<T>> {
        if wrote.is_pending() {
            return self.stalled(cx);
        }
        self.waiting = None;
        wrote
    }
}

impl AsyncRead for StallGuard {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for StallGuard {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let wrote = std::pin::Pin::new(&mut self.io).poll_write(cx, buf);
        self.timed(cx, wrote)
    }

    fn poll_write_vectored(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let wrote = std::pin::Pin::new(&mut self.io).poll_write_vectored(cx, bufs);
        self.timed(cx, wrote)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// How many connections each address holds, an IPv6 caller by its /64.
type Sources =
    std::sync::Arc<std::sync::Mutex<std::collections::HashMap<crate::session::Caller, usize>>>;

/// One connection counted against its address, until dropped.
struct SourcePlace {
    sources: Sources,
    who: crate::session::Caller,
}

impl SourcePlace {
    /// `None` when this address already holds `max` connections.
    fn take(sources: &Sources, peer: std::net::IpAddr, max: usize) -> Option<Self> {
        let who = crate::session::Caller::of(peer);
        let mut held = sources.lock().unwrap_or_else(|e| e.into_inner());
        let n = held.entry(who).or_insert(0);
        // At least one: a refusal never leaves an entry at zero behind.
        if *n >= max.max(1) {
            return None;
        }
        *n += 1;
        drop(held);
        Some(SourcePlace {
            sources: sources.clone(),
            who,
        })
    }
}

impl Drop for SourcePlace {
    fn drop(&mut self) {
        let mut held = self.sources.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = held.get_mut(&self.who) {
            *n -= 1;
            if *n == 0 {
                held.remove(&self.who);
            }
        }
    }
}

/// Serve `app` on `listener` until `shutdown` resolves, then let the open
/// connections finish. Each request carries `ConnectInfo<SocketAddr>`.
///
/// Not `axum::serve`, which sets neither of `limits`: a connection that sent
/// nothing, or headers that never end, held its task and its file descriptor
/// for good, and the descriptors are the same pool the peer connections draw
/// from. Here a request has `header_timeout` to finish its headers (an idle
/// keep-alive connection included), and past `max_connections` the next
/// connection waits in the kernel's backlog until one closes. HTTP/1 only, as
/// axum::serve was built here.
#[cfg(test)]
pub async fn serve(
    listener: tokio::net::TcpListener,
    app: axum::Router,
    limits: Limits,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    serve_tls(listener, app, limits, None, shutdown).await
}

/// The certificate and key `[daemon] tls_cert` and `tls_key` name, ready to
/// serve with; `None` when neither is set (plain http, as always). One set
/// without the other, an unreadable or empty file, a key that does not match
/// the certificate: an error that says which, so the daemon refuses to start
/// rather than serve http where https was asked for.
pub fn load_tls(cert: &str, key: &str) -> Result<Option<tokio_rustls::TlsAcceptor>, String> {
    use tokio_rustls::rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
    use tokio_rustls::rustls::{self, crypto::ring};
    let (cert, key) = (cert.trim(), key.trim());
    match (cert.is_empty(), key.is_empty()) {
        (true, true) => return Ok(None),
        (false, true) => return Err("[daemon] tls_cert is set but tls_key is not".into()),
        (true, false) => return Err("[daemon] tls_key is set but tls_cert is not".into()),
        (false, false) => {}
    }
    let cert_pem = std::fs::read(cert)
        .map_err(|e| format!("[daemon] tls_cert {cert}: cannot read the file: {e}"))?;
    let key_pem = std::fs::read(key)
        .map_err(|e| format!("[daemon] tls_key {key}: cannot read the file: {e}"))?;
    let chain = CertificateDer::pem_slice_iter(&cert_pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("[daemon] tls_cert {cert}: not a PEM certificate: {e}"))?;
    if chain.is_empty() {
        return Err(format!(
            "[daemon] tls_cert {cert}: no certificate in the file"
        ));
    }
    let key = PrivateKeyDer::from_pem_slice(&key_pem)
        .map_err(|e| format!("[daemon] tls_key {key}: not a PEM private key: {e}"))?;
    let mut config =
        rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("tls: {e}"))?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|e| format!("[daemon] tls_cert / tls_key: {e}"))?;
    // The server speaks HTTP/1 only.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Some(tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(
        config,
    ))))
}

/// `serve`, over TLS when `tls` is given: the handshake has `header_timeout`
/// like a request's headers, and a client that fails it is dropped.
pub async fn serve_tls(
    listener: tokio::net::TcpListener,
    app: axum::Router,
    limits: Limits,
    tls: Option<tokio_rustls::TlsAcceptor>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    use hyper_util::rt::{TokioIo, TokioTimer};
    use std::sync::Arc;
    use tower::ServiceExt;

    let slots = Arc::new(tokio::sync::Semaphore::new(limits.max_connections.max(1)));
    let sources = Sources::default();
    let graceful = hyper_util::server::graceful::GracefulShutdown::new();
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(limits.header_timeout);
    tokio::pin!(shutdown);

    loop {
        let permit = tokio::select! {
            p = slots.clone().acquire_owned() => p.expect("the semaphore is never closed"),
            _ = &mut shutdown => break,
        };
        let (stream, peer) = tokio::select! {
            r = listener.accept() => match r {
                Ok(v) => v,
                // A connection reset before it was accepted: nothing to do.
                Err(e) if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::ConnectionReset
                ) => continue,
                // Most likely a full descriptor table. Waiting a second, as
                // axum::serve did, gives the process a chance to close some.
                Err(e) => {
                    tracing::error!(error = %e, "api: accept failed");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            },
            _ = &mut shutdown => break,
        };
        // Closed at once rather than kept waiting: waiting would take a place.
        let Some(place) = SourcePlace::take(&sources, peer.ip(), limits.max_per_source) else {
            tracing::debug!(peer = %peer.ip(), "api: too many connections from one address");
            continue;
        };
        let stream = StallGuard::new(stream, limits.write_stall_timeout);
        let svc = app
            .clone()
            .layer(axum::Extension(axum::extract::ConnectInfo(peer)));
        let svc = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
            let (parts, body) = req.into_parts();
            let body = timed_body(
                body,
                limits.body_idle_timeout,
                limits.body_grace,
                limits.body_min_rate,
            );
            svc.clone().oneshot(hyper::Request::from_parts(parts, body))
        });
        // The headers and the request body are timed. The response has no time
        // limit, since the event stream and the log tail run for as long as a
        // tab is open: it is only cut when the client stops taking it
        // (`StallGuard`).
        match tls.clone() {
            None => {
                let conn = graceful.watch(builder.serve_connection(TokioIo::new(stream), svc));
                tokio::spawn(async move {
                    let _ = conn.await;
                    drop(place);
                    drop(permit);
                });
            }
            Some(acceptor) => {
                let watcher = graceful.watcher();
                let builder = builder.clone();
                tokio::spawn(async move {
                    let handshake =
                        tokio::time::timeout(limits.header_timeout, acceptor.accept(stream)).await;
                    if let Ok(Ok(stream)) = handshake {
                        let conn =
                            watcher.watch(builder.serve_connection(TokioIo::new(stream), svc));
                        let _ = conn.await;
                    }
                    drop(place);
                    drop(permit);
                });
            }
        }
    }
    drop(listener);
    graceful.shutdown().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    /// A server with a 1 s header timeout and `max` connections, answering
    /// "ok" with the caller's address.
    async fn server(max: usize) -> (SocketAddr, tokio::sync::oneshot::Sender<()>) {
        use axum::extract::ConnectInfo;
        let app = axum::Router::new().route(
            "/",
            axum::routing::get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move {
                format!("ok {}", peer.ip())
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let limits = Limits {
            header_timeout: Duration::from_secs(1),
            max_connections: max,
            ..Limits::default()
        };
        tokio::spawn(serve(listener, app, limits, async move {
            let _ = rx.await;
        }));
        (addr, tx)
    }

    /// Reads until the server closes the connection, or `within` runs out.
    async fn closed_within(s: &mut TcpStream, within: Duration) -> bool {
        let mut buf = [0u8; 1024];
        tokio::time::timeout(within, async {
            loop {
                match s.read(&mut buf).await {
                    Ok(0) | Err(_) => return,
                    Ok(_) => continue,
                }
            }
        })
        .await
        .is_ok()
    }

    async fn get(addr: SocketAddr) -> String {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut out = String::new();
        tokio::time::timeout(Duration::from_secs(5), s.read_to_string(&mut out))
            .await
            .unwrap()
            .unwrap();
        out
    }

    #[tokio::test]
    async fn a_request_is_served_with_its_caller_address() {
        let (addr, _stop) = server(4).await;
        let out = get(addr).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(out.ends_with("ok 127.0.0.1"), "{out}");
    }

    /// The timeout is on the headers only: a response that streams for longer,
    /// like the event stream, runs to its end.
    #[tokio::test]
    async fn a_long_response_is_not_cut_by_the_header_timeout() {
        let app = axum::Router::new().route(
            "/slow",
            axum::routing::get(|| async {
                let chunks = futures::stream::unfold(0u8, |n| async move {
                    if n == 5 {
                        return None;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    Some((
                        Ok::<_, std::convert::Infallible>(format!("chunk{n};")),
                        n + 1,
                    ))
                });
                axum::body::Body::from_stream(chunks)
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let limits = Limits {
            header_timeout: Duration::from_secs(1),
            max_connections: 4,
            ..Limits::default()
        };
        tokio::spawn(serve(listener, app, limits, std::future::pending()));
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET /slow HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut out = Vec::new();
        tokio::time::timeout(Duration::from_secs(6), s.read_to_end(&mut out))
            .await
            .unwrap()
            .unwrap();
        let out = String::from_utf8_lossy(&out);
        assert!(out.contains("chunk4;"), "the 2.5 s response was cut: {out}");
    }

    /// A request that declares a body and withholds it is cut at the body
    /// timeout and gives its slot back, instead of holding it for good.
    #[tokio::test]
    async fn a_stalled_request_body_frees_its_slot() {
        let app = axum::Router::new()
            .route(
                "/up",
                axum::routing::post(|body: String| async move { body }),
            )
            .route("/", axum::routing::get(|| async { "ok" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let limits = Limits {
            header_timeout: Duration::from_secs(1),
            max_connections: 1,
            body_idle_timeout: Duration::from_millis(500),
            ..Limits::default()
        };
        tokio::spawn(serve(listener, app, limits, std::future::pending()));
        let mut stalled = TcpStream::connect(addr).await.unwrap();
        stalled
            .write_all(b"POST /up HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\nab")
            .await
            .unwrap();
        assert!(
            closed_within(&mut stalled, Duration::from_secs(4)).await,
            "a body that never arrived kept its connection open"
        );
        let out = get(addr).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    }

    /// A body that keeps arriving is not cut while it is within the total.
    #[tokio::test]
    async fn a_body_that_keeps_arriving_is_served() {
        let app = axum::Router::new().route(
            "/up",
            axum::routing::post(|body: String| async move { body }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let limits = Limits {
            body_idle_timeout: Duration::from_millis(800),
            ..Limits::default()
        };
        tokio::spawn(serve(listener, app, limits, std::future::pending()));
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(
            b"POST /up HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 4\r\n\r\n",
        )
        .await
        .unwrap();
        for c in [b"a", b"b", b"c", b"d"] {
            tokio::time::sleep(Duration::from_millis(400)).await;
            s.write_all(c).await.unwrap();
        }
        let mut out = String::new();
        tokio::time::timeout(Duration::from_secs(5), s.read_to_string(&mut out))
            .await
            .unwrap()
            .unwrap();
        assert!(
            out.starts_with("HTTP/1.1 200") && out.ends_with("abcd"),
            "{out}"
        );
    }

    /// A body that keeps up the minimum rate is served however long it takes,
    /// with no fixed total: the budget grows with the bytes received. (A 4 GiB
    /// Transmission import over a slow link used to be cut at the old 600 s.)
    #[tokio::test]
    async fn a_steady_body_is_served_past_the_grace() {
        let app = axum::Router::new().route(
            "/up",
            axum::routing::post(|body: String| async move { body }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Grace far shorter than the upload: a fixed total would cut it.
        let limits = Limits {
            body_idle_timeout: Duration::from_secs(2),
            body_grace: Duration::from_millis(300),
            body_min_rate: 1,
            ..Limits::default()
        };
        tokio::spawn(serve(listener, app, limits, std::future::pending()));
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(
            b"POST /up HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 8\r\n\r\n",
        )
        .await
        .unwrap();
        for c in [b"a", b"b", b"c", b"d", b"e", b"f", b"g", b"h"] {
            tokio::time::sleep(Duration::from_millis(200)).await;
            s.write_all(c).await.unwrap();
        }
        let mut out = String::new();
        tokio::time::timeout(Duration::from_secs(5), s.read_to_string(&mut out))
            .await
            .unwrap()
            .unwrap();
        assert!(
            out.starts_with("HTTP/1.1 200") && out.ends_with("abcdefgh"),
            "a steady body past the grace was cut: {out}"
        );
    }

    /// A body that drips below the minimum rate is cut even when it never
    /// stays silent long enough to hit the idle timeout.
    #[tokio::test]
    async fn a_body_below_the_minimum_rate_is_cut() {
        let app = axum::Router::new()
            .route(
                "/up",
                axum::routing::post(|body: String| async move { body }),
            )
            .route("/", axum::routing::get(|| async { "ok" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Idle is generous (2 s) so a 200 ms drip never idles; the rate floor
        // (1 MiB/s) is what cuts it.
        let limits = Limits {
            header_timeout: Duration::from_secs(1),
            max_connections: 1,
            body_idle_timeout: Duration::from_secs(2),
            body_grace: Duration::from_millis(300),
            body_min_rate: 1 << 20,
            ..Limits::default()
        };
        tokio::spawn(serve(listener, app, limits, std::future::pending()));
        let mut dripping = TcpStream::connect(addr).await.unwrap();
        dripping
            .write_all(b"POST /up HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\n")
            .await
            .unwrap();
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let _ = dripping.write_all(b"x").await;
        }
        assert!(
            closed_within(&mut dripping, Duration::from_secs(2)).await,
            "a body dripping below the rate floor was not cut"
        );
        let out = get(addr).await;
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    }

    #[tokio::test]
    async fn a_connection_that_sends_nothing_is_closed() {
        let (addr, _stop) = server(4).await;
        let mut s = TcpStream::connect(addr).await.unwrap();
        assert!(
            closed_within(&mut s, Duration::from_secs(4)).await,
            "an idle connection stayed open"
        );
    }

    #[tokio::test]
    async fn headers_that_never_end_are_cut_off() {
        let (addr, _stop) = server(4).await;
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n").await.unwrap();
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = s.write_all(b"X-Slow: 1\r\n").await;
        }
        assert!(
            closed_within(&mut s, Duration::from_secs(4)).await,
            "a request that never finished its headers stayed open"
        );
    }

    #[tokio::test]
    async fn connections_beyond_the_limit_wait_for_a_free_slot() {
        let (addr, _stop) = server(2).await;
        // Two connections that hold their slot (headers started, not finished).
        let mut held = Vec::new();
        for _ in 0..2 {
            let mut s = TcpStream::connect(addr).await.unwrap();
            s.write_all(b"GET / HTTP/1.1\r\n").await.unwrap();
            held.push(s);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        // A third is accepted by the kernel but not served while both are held.
        let mut third = TcpStream::connect(addr).await.unwrap();
        third
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut buf = [0u8; 64];
        let early = tokio::time::timeout(Duration::from_millis(300), third.read(&mut buf)).await;
        assert!(
            early.is_err(),
            "the third connection was served while the limit was reached"
        );
        // The held ones time out (1 s), which frees the slots.
        let mut out = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), third.read_to_end(&mut out))
            .await
            .unwrap()
            .unwrap();
        assert!(String::from_utf8_lossy(&out).starts_with("HTTP/1.1 200"));
    }

    fn b64(data: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in data.chunks(3) {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            for k in 0..4 {
                if k <= c.len() {
                    out.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    fn pem(label: &str, der: &[u8]) -> String {
        let body = b64(der)
            .as_bytes()
            .chunks(64)
            .map(|l| std::str::from_utf8(l).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        format!("-----BEGIN {label}-----\n{body}\n-----END {label}-----\n")
    }

    /// A self-signed certificate for `localhost` made for this run, written as
    /// PEM files under a directory of its own: (dir, cert path, key path, DER).
    fn pem_files(tag: &str) -> (std::path::PathBuf, String, String, Vec<u8>) {
        let made = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let dir = std::env::temp_dir().join(format!("hydra-tls-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (c, k) = (dir.join("cert.pem"), dir.join("key.pem"));
        std::fs::write(&c, pem("CERTIFICATE", made.cert.der())).unwrap();
        std::fs::write(&k, pem("PRIVATE KEY", &made.key_pair.serialize_der())).unwrap();
        (
            dir,
            c.display().to_string(),
            k.display().to_string(),
            made.cert.der().to_vec(),
        )
    }

    /// `tls_cert` and `tls_key` absent: no acceptor, http as always. Present
    /// and usable: an acceptor. One without the other, a missing file, a file
    /// that holds no certificate or no key, a key that is not the
    /// certificate's: a refusal that names the setting.
    #[test]
    fn tls_files_are_loaded_or_refused_with_a_reason() {
        assert!(load_tls("", "").unwrap().is_none());
        assert!(load_tls("  ", "").unwrap().is_none());
        let (dir, cert, key, _) = pem_files("load");
        assert!(load_tls(&cert, &key).unwrap().is_some());
        let e = load_tls(&cert, "").err().unwrap();
        assert!(e.contains("tls_key"), "{e}");
        let e = load_tls("", &key).err().unwrap();
        assert!(e.contains("tls_cert"), "{e}");
        let e = load_tls(&format!("{cert}.absent"), &key).err().unwrap();
        assert!(e.contains("tls_cert") && e.contains("cannot read"), "{e}");
        let e = load_tls(&cert, &format!("{key}.absent")).err().unwrap();
        assert!(e.contains("tls_key") && e.contains("cannot read"), "{e}");
        // A key where the certificate should be, and the reverse.
        assert!(load_tls(&key, &key).err().unwrap().contains("tls_cert"));
        assert!(load_tls(&cert, &cert).err().unwrap().contains("tls_key"));
        // Another certificate's key.
        let (dir2, _, other_key, _) = pem_files("other");
        let e = load_tls(&cert, &other_key).err().unwrap();
        assert!(e.contains("tls_cert / tls_key"), "{e}");
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }

    /// With a certificate the port speaks https: a client that trusts it is
    /// served, and a plain-text request gets no HTTP answer.
    #[tokio::test]
    async fn the_api_answers_https_when_a_certificate_is_given() {
        use tokio_rustls::rustls;
        let (dir, cert, key, der) = pem_files("serve");
        let acceptor = load_tls(&cert, &key).unwrap().unwrap();
        let app = axum::Router::new().route("/", axum::routing::get(|| async { "secure" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let limits = Limits {
            header_timeout: Duration::from_secs(2),
            ..Limits::default()
        };
        tokio::spawn(serve_tls(
            listener,
            app,
            limits,
            Some(acceptor),
            async move {
                let _ = rx.await;
            },
        ));

        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(rustls::pki_types::CertificateDer::from(der))
            .unwrap();
        let client = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
        let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(client));
        let tcp = TcpStream::connect(addr).await.unwrap();
        let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
        let mut tls = connector.connect(name, tcp).await.expect("the handshake");
        tls.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut got = Vec::new();
        let _ = tls.read_to_end(&mut got).await;
        let got = String::from_utf8_lossy(&got).into_owned();
        assert!(
            got.starts_with("HTTP/1.1 200") && got.ends_with("secure"),
            "{got}"
        );

        // Plain http on the same port is not answered.
        let mut plain = TcpStream::connect(addr).await.unwrap();
        plain
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut got = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), plain.read_to_end(&mut got)).await;
        assert!(
            !String::from_utf8_lossy(&got).contains("HTTP/1.1 200"),
            "{}",
            String::from_utf8_lossy(&got)
        );
        let _ = tx.send(());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A server answering `/` with "ok", `/big` with `size` zero bytes in one
    /// piece and `/pieces` with the same in pieces of 64 KiB.
    async fn big_server(size: usize, limits: Limits) -> SocketAddr {
        let app = axum::Router::new()
            .route("/", axum::routing::get(|| async { "ok" }))
            .route(
                "/big",
                axum::routing::get(move || async move { vec![0u8; size] }),
            )
            .route(
                "/pieces",
                axum::routing::get(move || async move {
                    let piece = axum::body::Bytes::from(vec![0u8; 64 << 10]);
                    let pieces = std::iter::repeat_n(piece, size >> 16)
                        .map(Ok::<_, std::convert::Infallible>);
                    axum::body::Body::from_stream(futures::stream::iter(pieces))
                }),
            )
            .route(
                "/up",
                axum::routing::post(|b: axum::body::Bytes| async move { b.len().to_string() }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve(listener, app, limits, std::future::pending()));
        addr
    }

    /// Whether a request made now is answered within `within`.
    async fn answered(addr: SocketAddr, within: Duration) -> bool {
        let ask = async {
            let mut s = TcpStream::connect(addr).await.ok()?;
            s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
                .await
                .ok()?;
            let mut out = String::new();
            s.read_to_string(&mut out).await.ok()?;
            out.starts_with("HTTP/1.1 200").then_some(())
        };
        matches!(tokio::time::timeout(within, ask).await, Ok(Some(())))
    }

    /// A client that asks for a response and takes none of it gives its place
    /// back once the response has been stuck for the timeout.
    #[tokio::test]
    async fn a_response_nobody_reads_frees_its_slot() {
        assert_unread_frees_its_slot("/pieces", Limits::default().header_timeout).await;
    }

    /// The same for a response handed over in one piece. Windows takes it whole
    /// whatever its size: nothing waits to be written, and the place comes back
    /// when no other request follows on the connection.
    #[tokio::test]
    async fn a_response_in_one_piece_nobody_reads_frees_its_slot() {
        assert_unread_frees_its_slot("/big", Duration::from_secs(1)).await;
    }

    async fn assert_unread_frees_its_slot(path: &str, header_timeout: Duration) {
        let addr = big_server(
            32 << 20,
            Limits {
                header_timeout,
                max_connections: 1,
                write_stall_timeout: Duration::from_millis(500),
                ..Limits::default()
            },
        )
        .await;
        let mut stuck = TcpStream::connect(addr).await.unwrap();
        stuck
            .write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(
            answered(addr, Duration::from_secs(8)).await,
            "{path}: a response that is never read kept the only place"
        );
        drop(stuck);
    }

    /// A slow reader is served to the end, however far behind it is: what
    /// counts is that it takes something, not how fast.
    #[tokio::test]
    async fn a_slow_reader_gets_the_whole_response() {
        const SIZE: usize = 4 << 20;
        let addr = big_server(
            SIZE,
            Limits {
                write_stall_timeout: Duration::from_secs(1),
                ..Limits::default()
            },
        )
        .await;
        let sock = tokio::net::TcpSocket::new_v4().unwrap();
        // A small window: what the server sees taken is what is read here.
        sock.set_recv_buffer_size(128 * 1024).unwrap();
        let mut s = sock.connect(addr).await.unwrap();
        s.write_all(b"GET /big HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut got = 0usize;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match s.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) => panic!("cut after {got} bytes: {e}"),
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        assert!(got > SIZE, "cut after {got} of {SIZE} bytes");
    }

    /// A stream that is quiet for longer than the write timeout has nothing
    /// waiting to be read, and is not cut.
    #[tokio::test]
    async fn a_quiet_stream_is_not_a_stuck_response() {
        let app = axum::Router::new().route(
            "/events",
            axum::routing::get(|| async {
                let frames = futures::stream::unfold(0u8, |n| async move {
                    if n == 3 {
                        return None;
                    }
                    tokio::time::sleep(Duration::from_millis(900)).await;
                    Some((
                        Ok::<_, std::convert::Infallible>(format!("frame{n};")),
                        n + 1,
                    ))
                });
                axum::body::Body::from_stream(frames)
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let limits = Limits {
            write_stall_timeout: Duration::from_millis(300),
            ..Limits::default()
        };
        tokio::spawn(serve(listener, app, limits, std::future::pending()));
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET /events HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut out = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), s.read_to_end(&mut out))
            .await
            .unwrap()
            .unwrap();
        let out = String::from_utf8_lossy(&out);
        assert!(out.contains("frame2;"), "a quiet stream was cut: {out}");
    }

    /// What a body sent in a burst does not buy it the right to drip the rest:
    /// the minimum rate is kept up all along.
    #[tokio::test]
    async fn a_body_that_bursts_then_drips_is_cut() {
        let addr = big_server(
            1,
            Limits {
                max_connections: 1,
                body_idle_timeout: Duration::from_millis(500),
                body_grace: Duration::from_millis(300),
                body_min_rate: 1024,
                ..Limits::default()
            },
        )
        .await;
        let mut s = TcpStream::connect(addr).await.unwrap();
        const SENT: usize = 100 * 1024;
        s.write_all(
            format!(
                "POST /up HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n",
                SENT + 100
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        s.write_all(&vec![b'x'; SENT]).await.unwrap();
        let drip = tokio::spawn(async move {
            for _ in 0..60 {
                tokio::time::sleep(Duration::from_millis(200)).await;
                if s.write_all(b"x").await.is_err() {
                    break;
                }
            }
        });
        assert!(
            answered(addr, Duration::from_secs(6)).await,
            "a body dripping after a burst kept the only place"
        );
        drip.abort();
    }

    /// One address cannot take every place: another is still served.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn one_address_does_not_take_every_place() {
        let addr = big_server(
            1,
            Limits {
                max_connections: 4,
                max_per_source: 2,
                ..Limits::default()
            },
        )
        .await;
        let mut held = Vec::new();
        for _ in 0..4 {
            let mut s = TcpStream::connect(addr).await.unwrap();
            let _ = s.write_all(b"GET / HTTP/1.1\r\n").await;
            held.push(s);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        let sock = tokio::net::TcpSocket::new_v4().unwrap();
        sock.bind("127.0.0.2:0".parse().unwrap()).unwrap();
        let mut other = sock.connect(addr).await.unwrap();
        other
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut out = String::new();
        let r = tokio::time::timeout(Duration::from_secs(5), other.read_to_string(&mut out)).await;
        assert!(
            r.is_ok() && out.starts_with("HTTP/1.1 200"),
            "another address was not served while one held its places: {out}"
        );
        drop(held);
    }
}
