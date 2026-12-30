//! The web-platform-tests the pin names as `served`, those of `fetch`, each run
//! whole by a program in a run's box whose `fetch` is `net.fetch` through the
//! helper, and held to `wpt/expectations.json` as `tests/wpt.rs` holds the rest.
//!
//! They're run against upstream's own server (`served.py`), from the fetched
//! files, in a `python3` outside the box, at ports of loopback the kernel gives.
//! A test's page is at `http://localhost`, a file named `.https.` too: the
//! server ends a body that has no length with no `close_notify`, which
//! `net.fetch` refuses over TLS. Its other host is `127.0.0.1`, as upstream's
//! helper has it for a page at `localhost`, so no name is looked up elsewhere.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};

use gro_runtime::net_testing::tls_server::AUTHORITY;

use super::fetches::{asking, snapshot, with_program};
use super::suite;
use super::support::{self, DEADLINE, KillOnDrop};
use super::{TRUSTS_OURS, shown};

/// What a page has and a run doesn't: its URL, as `location`, and a `fetch`,
/// which takes a relative URL and sends the page as the referrer of a request
/// that names none.
const PAGE: &str = "globalThis.location = new URL('PAGE_URL');
globalThis.fetch = (...args) => {
	const [input, init] = args;
	if (args.length === 0 || input instanceof Request) return net.fetch(...args);
	return net.fetch(to_absolute(input), {referrer: location.href, ...init});
};
";

/// Upstream's server. It ends when this is dropped, and when this process ends,
/// however it does: its stdin is held here and nowhere else.
struct Server {
    port: u16,
    _process: KillOnDrop,
}

impl Server {
    fn start() -> Self {
        let mut command = Command::new("python3");
        command
            .arg("-IB")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/net_helper/served.py"))
            .arg(suite::files())
            .arg(Path::new(AUTHORITY).parent().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut process = KillOnDrop(command.spawn().unwrap_or_else(|error| {
            panic!("python3, which runs upstream's server, didn't start: {error}")
        }));
        let said = support::lines(process.stdout.take().unwrap()).recv_timeout(DEADLINE);
        let port = said.ok().and_then(|line| line.trim_end().parse().ok());
        Self {
            port: port
                .unwrap_or_else(|| panic!("upstream's server didn't start: what it said is above")),
            _process: process,
        }
    }

    /// The file at `path` as the server gives it, a template filled in.
    fn get(&self, path: &str) -> String {
        let ask = || -> std::io::Result<String> {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port))?;
            let host = format!("localhost:{}", self.port);
            write!(stream, "GET /{path} HTTP/1.0\r\nHost: {host}\r\n\r\n")?;
            let mut response = String::new();
            stream.read_to_string(&mut response)?;
            Ok(response)
        };
        let response =
            ask().unwrap_or_else(|error| panic!("upstream's server, asked for {path}: {error}"));
        let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
        assert_eq!(head.split(' ').nth(1), Some("200"), "{path}: {head}");
        body.to_owned()
    }
}

/// Every served test passes but what's listed, and everything listed fails.
pub fn case() {
    suite::require_files();
    let snapshot = snapshot("served_snapshot");
    let server = Server::start();
    // the last for the server's certificate
    let hosts = format!("localhost,127.0.0.1,{TRUSTS_OURS}");
    suite::hold(true, |path| {
        let page = path.strip_suffix(".js").unwrap();
        let page = format!("http://localhost:{}/{page}.html", server.port);
        let setup = PAGE.replace("PAGE_URL", &page);
        let module = suite::module(path, &page, &setup, |path| server.get(path));
        let project = with_program(&format!("served_{}", path.replace('/', "_")), &module);
        let args = ["fetches", shown(&snapshot), shown(&project), &hosts];
        let output = support::spawn(asking(&args), b"");
        // after what the program printed, how it ended and what it was refused: its
        // report is the last line only of a run that ended well, refused nothing
        let printed = String::from_utf8_lossy(&output.stdout);
        let reported = printed
            .strip_suffix("ok\n\n")
            .filter(|_| output.status.success());
        let lines: Vec<&str> = printed.lines().collect();
        let ended = lines[lines.len().saturating_sub(2)..].join(" ");
        let stderr = String::from_utf8_lossy(&output.stderr);
        (
            reported.unwrap_or(&printed).to_owned(),
            format!("{ended} {} {stderr}", output.status),
        )
    });
}
