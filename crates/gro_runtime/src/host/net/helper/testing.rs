//! A blocking client of the network helper, for a test whose process is the
//! run: the run's own side of the link, on a runtime this holds.

use std::io;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::runtime::Runtime;
use url::Host;

use super::super::hosts::Endpoint;
use super::super::link::{Link, LinkStream, WAIT_LIMIT};
use super::ReadyHelper;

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

    /// Connects to `host`.
    ///
    /// # Errors
    ///
    /// Returns the error's text, a run's own.
    pub fn connect(&self, host: &str, port: u16) -> Result<LinkStream, String> {
        let host = Host::parse(host).map_err(|error| error.to_string())?;
        self.runtime
            .block_on(self.link.connect(&Endpoint { host, port }))
            .map_err(|error| error.to_string())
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
