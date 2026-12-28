"""Upstream's own server of the web-platform-tests, on loopback, for served.rs.

usage: python3 -IB served.py <the fetched files> <a directory of test certificates>

Prints the port of its first `http:` server once every server takes
connections, and ends when its stdin does, so it never outlives the test that
holds the other end, however that ends. It's one process: upstream keeps what
its handlers store in a second, which nothing here needs.
"""

import os
import sys
import threading
import types

FILES, CERTIFICATES = sys.argv[1:]


class Unused(types.ModuleType):
    """A library wptserve imports for HTTP/2 and WebSockets alone, neither
    served here: every name in it is an exception, which a class can extend and
    an `except` can name."""

    def __getattr__(self, name):
        return type(name, (Exception,), {})


for name in (
    "h2.config",
    "h2.connection",
    "h2.events",
    "h2.exceptions",
    "h2.settings",
    "h2.utilities",
    "hpack.struct",
    "hyperframe.frame",
    "pywebsocket3",
    "pywebsocket3.handshake",
    "pywebsocket3.handshake.base",
):
    sys.modules[name] = Unused(name)

sys.path.insert(0, os.path.join(FILES, "tools", "wptserve"))
from wptserve import config, request, server, stash

# the store, in this process, where a request would connect to the other's
stash.Stash._proxy = {}
stash.Stash.lock = threading.Lock()
stash.store_env_config("", b"")

KEY, CERTIFICATE, AUTHORITY = (
    os.path.join(CERTIFICATES, name)
    for name in ("server.key", "server.crt", "authority.crt")
)


def bound(**options):
    """A server at a port the kernel gives, its config set once each has one."""
    return server.WebTestHttpd(
        host="127.0.0.1", port=0, doc_root=FILES, config={}, **options
    )


def bound_tls():
    return bound(use_ssl=True, key_file=KEY, certificate=CERTIFICATE)


servers = {"http": [bound(), bound()], "https": [bound_tls(), bound_tls()]}
built = config.ConfigBuilder(
    server.get_logger(),
    browser_host="localhost",
    alternate_hosts={"alt": "127.0.0.1"},
    subdomains={"www2"},
    doc_root=FILES,
    ports={scheme: [each.port for each in made] for scheme, made in servers.items()},
    ssl={
        "type": "pregenerated",
        "pregenerated": {
            "host_key_path": KEY,
            "host_cert_path": CERTIFICATE,
            "ca_cert_path": AUTHORITY,
        },
    },
)
with built as request.Server.config:
    for made in servers.values():
        for each in made:
            each.start()
    print(servers["http"][0].port, flush=True)
    sys.stdin.buffer.read()
    # with no wait for a response still being sent
    os._exit(0)
