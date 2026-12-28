//! What the tests of the network's processes and connections share.

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::{TcpListener, TcpSocket, TcpStream};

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
pub fn trusting_ours() -> Tls {
    Tls::trusting(AUTHORITY.into())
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
