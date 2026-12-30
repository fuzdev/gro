//! A blocking client of the network helper, for a test whose process is the
//! run: the run's own side of the link, on a runtime this holds.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::runtime::Runtime;
use url::Host;

use super::super::connect::{ConnectFailure, Scheme};
use super::super::hosts::Endpoint;
use super::super::link::{Link, LinkError, LinkStream, WAIT_LIMIT};
use super::super::tls::Tls;
use super::super::wire::Grant;
use super::{Asked, ReadyHelper, serve_by};

/// [`serve`](super::serve), trusting the certificate authorities in `bundle` and
/// none of the system's.
pub fn serve_trusting(bundle: PathBuf, asked: Asked) -> u8 {
    serve_by(Tls::trusting(bundle), asked)
}

/// The first message of a run granted `hosts`.
pub fn first_message(hosts: &[&str]) -> Vec<u8> {
    let hosts: Vec<String> = hosts.iter().map(|host| (*host).to_owned()).collect();
    Grant::encode(&hosts)
}

/// Whether `asked` grants `host`, spelled so.
pub fn grants(asked: &Asked, host: &str) -> bool {
    let grant = asked.grant.as_ref();
    grant.is_some_and(|Grant(hosts)| hosts.iter().any(|granted| granted == host))
}

/// The run's link to its helper.
#[derive(Debug)]
pub struct Client {
    link: Link,
    runtime: Runtime,
}

impl Client {
    /// The client of `helper`.
    ///
    /// # Errors
    ///
    /// Returns why the runtime couldn't be made or the pair watched.
    pub fn new(helper: ReadyHelper) -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let link = runtime.block_on(async { Link::new(helper, WAIT_LIMIT) })?;
        Ok(Self { link, runtime })
    }

    /// Connects to `host`, for `http:`.
    ///
    /// Where this process's user has more descriptors on their way than this
    /// process may have open, another test's among them, it tries again until it
    /// hasn't.
    ///
    /// # Errors
    ///
    /// Returns the error's text, a run's own.
    pub fn connect(&self, host: &str, port: u16) -> Result<LinkStream, String> {
        let host = Host::parse(host).map_err(|error| error.to_string())?;
        let endpoint = Endpoint { host, port };
        let too_many = ConnectFailure::Unmade(libc::ETOOMANYREFS);
        self.runtime.block_on(async {
            loop {
                match self.link.connect(&endpoint, Scheme::Http).await {
                    Err(LinkError::Connect(error)) if error.failure == too_many => {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    connected => return connected.map_err(|error| error.to_string()),
                }
            }
        })
    }

    /// Writes `bytes`, and nothing after them.
    ///
    /// # Errors
    ///
    /// Returns the stream's error.
    pub fn write(&self, stream: &mut LinkStream, bytes: &[u8]) -> io::Result<()> {
        self.runtime.block_on(async {
            stream.write_all(bytes).await?;
            stream.shutdown().await
        })
    }

    /// Reads `stream` to its end.
    ///
    /// # Errors
    ///
    /// Returns how it was cut.
    pub fn read(&self, stream: &mut LinkStream) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.runtime
            .block_on(stream.read_to_end(&mut bytes))
            .map(|_| bytes)
    }
}
