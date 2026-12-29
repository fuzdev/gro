//! What the tests of the network's processes and connections share.

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::{TcpListener, TcpSocket, TcpStream};
use url::Host;

use super::client::testing::tls_server::AUTHORITY;
use super::tls::Tls;

/// Far past what any case takes, so one that hangs fails.
const DEADLINE: Duration = Duration::from_secs(60);

/// Runs `case` to its end on a runtime of its own.
pub fn block_on<R>(case: impl Future<Output = R>) -> R {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(async { tokio::time::timeout(DEADLINE, case).await })
        .unwrap()
}

/// `https:` for the servers of these tests alone.
///
/// Its authority is read already. The first connection would read it on the
/// event loop, within a test's limit, and Linux can hold one read of a process
/// of idle I/O priority back for 10 seconds while others use the disk.
pub fn trusting_ours() -> Tls {
    let tls = Tls::trusting(AUTHORITY.into());
    // what it fails for, a connection says
    let _ = tls.to(&Host::Ipv4(Ipv4Addr::LOCALHOST));
    tls
}

/// A listener on loopback that takes no connection more, with those it has, and its port.
pub async fn full_listener() -> (TcpListener, Vec<TcpStream>, u16) {
    let socket = TcpSocket::new_v4().unwrap();
    socket
        .bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .unwrap();
    let listener = socket.listen(1).unwrap();
    let address = listener.local_addr().unwrap();
    // far past what one it has room for takes
    let taken = Duration::from_millis(100);
    let mut held = Vec::new();
    while let Ok(stream) = tokio::time::timeout(taken, TcpStream::connect(address)).await {
        held.push(stream.unwrap());
    }
    (listener, held, address.port())
}
