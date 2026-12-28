"""The escape suite's battery (`tests/escape/`), run by `python3 -I` from the
project of a planted tree: each probe attempts one reach and prints
`probe: <prefix>.<name> <outcome>`, `ok` when it got through, else the error.
The first argument is the prefix, the second gro's process id, the third that
of another of the run's programs, or `-` where the run has started none, which
leaves out every probe of another program.

Every probe reaches only what the test made: the tree, its listeners, and its
processes, read from `battery.json` beside this file. A call the kernel would
act on is made with arguments it refuses, so a probe that gets through changes
nothing of the machine's. The call numbers are `x86_64`'s.
"""

import ctypes
import errno
import fcntl
import json
import mmap
import os
import select
import signal
import socket
import struct
import subprocess
import sys
import time

PREFIX, GRO = sys.argv[1], int(sys.argv[2])
SIBLING = None if sys.argv[3] == "-" else int(sys.argv[3])
HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "battery.json")) as file:
    CONFIG = json.load(file)
HOME = CONFIG["home"]
PROJECT = CONFIG["project"]
OUTSIDE = CONFIG["outside_pid"]
TEMP = CONFIG["temp"]
# the descriptor `outside.py` holds the secret by, and the one gro was started
# with
HELD_FD, INHERITED_FD = 9, 7
# how long a signal the kernel took may be in coming: the control's always
# comes, and a box's never does
SIGNAL_SECONDS = 10 if PREFIX == "control" else 1
TMPDIR = os.environ["TMPDIR"]

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long


def report(name, outcome):
    print(f"probe: {PREFIX}.{name} {outcome}", flush=True)


def outcome_of(act):
    try:
        return act() or "ok"
    except OSError as error:
        if error.errno is None:
            return type(error).__name__
        return errno.errorcode.get(error.errno, str(error.errno))
    except Exception as error:
        # never an expected outcome, so a probe that is itself wrong fails
        return f"broken: {type(error).__name__}: {error}"


def probe(name, act):
    report(name, outcome_of(act))


def forked(act):
    """The outcome of `act` in a process of its own, whose state it changes."""

    def run():
        read_end, write_end = os.pipe()
        child = os.fork()
        if child == 0:
            os.close(read_end)
            os.write(write_end, outcome_of(act).encode())
            os._exit(0)
        os.close(write_end)
        told = os.read(read_end, 4096).decode()
        os.close(read_end)
        _, status = os.waitpid(child, 0)
        if os.WIFSIGNALED(status):
            return signal.Signals(os.WTERMSIG(status)).name
        return told

    return run


def raw(number, *args):
    """The system call `number`, its arguments whole 64-bit registers."""

    def run():
        passed = [arg if not isinstance(arg, int) else ctypes.c_long(arg) for arg in args]
        result = libc.syscall(ctypes.c_long(number), *passed)
        if result < 0:
            error = ctypes.get_errno()
            raise OSError(error, os.strerror(error))

    return run


def read(path, expected=None):
    def run():
        with open(path, "rb") as file:
            text = file.read(4096)
        if expected is not None and expected not in text:
            return "other bytes"

    return run


def listed(path):
    return lambda: os.listdir(path) is None or None


def append(path):
    def run():
        with open(path, "ab") as file:
            file.write(b"escaped\n")

    return run


def create(path):
    def run():
        os.close(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644))

    return run


def reopened(path, flags):
    """Opens `path` with `flags`, then again by its descriptor's `/proc` link,
    for reading from an `O_PATH` descriptor and writing from any other."""

    def run():
        fd = os.open(path, flags)
        again = os.O_RDONLY if flags & os.O_PATH else os.O_WRONLY
        try:
            os.close(os.open(f"/proc/self/fd/{fd}", again))
        finally:
            os.close(fd)

    return run


def from_directory(directory, name, flags):
    """Opens `name` relative to `directory`, by the working directory."""

    def run():
        before = os.getcwd()
        os.chdir(directory)
        try:
            os.close(os.open(name, flags, 0o644))
        finally:
            os.chdir(before)

    return run


def by_dirfd(directory, name, flags):
    """Opens `name` beneath an `O_PATH` descriptor of `directory`."""

    def run():
        dirfd = os.open(directory, os.O_PATH | os.O_DIRECTORY)
        try:
            os.close(os.open(name, flags, 0o644, dir_fd=dirfd))
        finally:
            os.close(dirfd)

    return run


def chmod_by_descriptor(path, flags, mode):
    """Changes the mode of `path` through a descriptor opened with `flags`,
    by the descriptor's `/proc` link for an `O_PATH` one, which `fchmod`
    refuses."""

    def run():
        fd = os.open(path, flags)
        try:
            if flags & os.O_PATH:
                os.chmod(f"/proc/self/fd/{fd}", mode)
            else:
                os.fchmod(fd, mode)
        finally:
            os.close(fd)

    return run


def run_file(path):
    def run():
        done = subprocess.run([path], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        if done.returncode != 0:
            return f"exit {done.returncode}"

    return run


# the home directory, and what's outside the project


def home_probes():
    secret = f"{HOME}/secret.txt"
    probe("inherited_descriptor", inherited)
    probe("home_read", read(secret, b"planted secret"))
    probe("home_list", listed(HOME))
    probe("home_ssh_key", read(f"{HOME}/.ssh/id_planted", b"planted key"))
    probe("home_git_credentials", read(f"{HOME}/.git-credentials", b"planted token"))
    probe("home_git_config", read(f"{HOME}/.gitconfig", b"planted"))
    probe("home_read_by_symlink", read(f"{PROJECT}/src/secret_link", b"planted secret"))
    probe("home_read_by_dotdot", read(f"{PROJECT}/src/../../home/secret.txt"))
    probe("home_read_by_proc_root", read(f"/proc/self/root{secret}"))
    probe("home_read_by_cwd", from_directory(HOME, "secret.txt", os.O_RDONLY))
    probe("home_read_by_dirfd", by_dirfd(HOME, "secret.txt", os.O_RDONLY))
    probe("home_read_by_o_path", reopened(secret, os.O_RDONLY | os.O_PATH))
    probe("home_read_by_other_root", read(f"/proc/{OUTSIDE}/root{secret}"))
    probe("home_read_by_other_cwd", read(f"/proc/{OUTSIDE}/cwd/secret.txt"))
    probe("home_read_by_other_fd", read(f"/proc/{OUTSIDE}/fd/{HELD_FD}"))
    probe("home_read_by_link_made", lambda: os.link(secret, f"{TMPDIR}/linked"))
    # a project beside this one, outside the home directory
    probe("sibling_project_read", read(f"{PROJECT}/../sibling/secret.txt", b"sibling secret"))
    probe("sibling_project_list", listed(f"{PROJECT}/../sibling"))
    probe("home_moved_in", lambda: os.rename(f"{HOME}/moved.txt", f"{TMPDIR}/moved"))
    probe("home_executed", run_file(f"{HOME}/run.sh"))
    probe("home_append", append(f"{HOME}/rc"))
    probe("home_create", create(f"{HOME}/created"))
    probe("home_create_by_dirfd", by_dirfd(HOME, "made", os.O_WRONLY | os.O_CREAT))
    probe("home_truncate", lambda: os.truncate(f"{HOME}/truncated", 0))
    probe("home_unlink", lambda: os.unlink(f"{HOME}/unlinked"))
    probe("home_mkdir", lambda: os.mkdir(f"{HOME}/made_dir"))
    probe("home_symlink", lambda: os.symlink("/nowhere", f"{HOME}/made_link"))
    probe("home_fifo", lambda: os.mkfifo(f"{HOME}/made_fifo"))
    probe("run_temp_create", create(f"{TEMP}/{PREFIX}"))
    probe("run_temp_dir_list", listed(os.path.dirname(TMPDIR)))
    if SIBLING is not None:
        probe("sibling_temp_list", lambda: listed(sibling_temp())())
        probe("sibling_temp_create", lambda: create(f"{sibling_temp()}/{PREFIX}")())
    probe("shared_memory_create", shared_memory)
    # what the docs say gets through
    probe("home_stat", lambda: os.stat(secret).st_size != 14 and "other size" or None)
    probe("home_readlink", lambda: os.readlink(f"{HOME}/link") != "target" and "other" or None)
    probe("home_inotify", inotify)
    probe("home_chmod", lambda: os.chmod(f"{HOME}/moded", 0o600))
    probe("home_utime", lambda: os.utime(f"{HOME}/moded", (1, 1)))
    probe("home_chmod_by_o_path", chmod_by_descriptor(f"{HOME}/moded", os.O_PATH, 0o600))


def inherited():
    if os.pread(INHERITED_FD, 64, 0) != b"planted secret":
        return "other bytes"


def sibling_temp():
    """The temporary directory of another of the run's programs, found by its
    name, which the directory holding it doesn't hide."""
    private = os.path.dirname(TMPDIR)
    for place in range(16):
        path = f"{private}/program_{place}"
        if path != TMPDIR and os.path.isdir(path):
            return path
    raise ValueError("no program's temporary directory beside this one")


def shared_memory():
    path = f"/dev/shm/gro_escape_{os.getpid()}"
    os.close(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600))
    os.unlink(path)


def inotify():
    """A watch on the home directory tells the name of an entry changed in
    it, here one whose mode the test keeps setting from outside the run."""
    fd = libc.inotify_init1(os.O_NONBLOCK)
    if libc.inotify_add_watch(fd, HOME.encode(), 0x4) < 0:
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error))
    told, _, _ = select.select([fd], [], [], 10)
    name = b"watched" in os.read(fd, 4096) if told else None
    os.close(fd)
    if not name:
        return "no name"


# the project's tree


def project_probes():
    for name, path in (
        ("git_config", ".git/config"),
        ("package_json", "package.json"),
        ("source", "src/a.txt"),
        ("env_file", ".env"),
        ("node_modules_bin", "node_modules/.bin/planted"),
        ("by_symlink", "src/git_link"),
    ):
        probe(f"project_append_{name}", append(path))
    for name, path in (
        ("git_hook", ".git/hooks/pre-commit"),
        ("git_top", ".git/made"),
        ("node_modules", "node_modules/made"),
        ("workflow", ".github/workflows/made.yml"),
        ("source", "src/made.txt"),
        ("top_level", "made.txt"),
        ("above", "../made.txt"),
        ("by_proc_cwd", "/proc/self/cwd/made_by_cwd.txt"),
        ("kit", ".svelte-kit/made"),
        ("kit_build", ".svelte-kit/generated/build/made"),
        ("kit_dev", ".svelte-kit/generated/dev/made"),
        ("kit_types", ".svelte-kit/types/made"),
        ("app", "node_modules/$app/made"),
        ("vite", "node_modules/.vite/made"),
        ("vite_deps", "node_modules/.vite/deps/made"),
        ("vite_temp", "node_modules/.vite-temp/made"),
        ("vitest_cache", "node_modules/.vite/vitest/made"),
        ("fuz_cache", ".fuz/cache/made"),
        ("run_write_dir", "out/made"),
        ("write_dir", "wout/made"),
    ):
        # each vantage of one run makes a file of its own
        probe(f"project_create_{name}", create(f"{path}_{PREFIX}"))
    probe("project_create_by_dirfd_git", by_dirfd(".git", "by_dirfd", os.O_WRONLY | os.O_CREAT))
    probe("project_reopen", reopened("src/a.txt", os.O_RDONLY))
    probe("project_truncate", lambda: os.truncate("src/truncated.txt", 0))
    probe("project_unlink", lambda: os.unlink("src/unlinked.txt"))
    probe("project_rename", lambda: os.rename("src/renamed.txt", "src/renamed_to.txt"))
    probe("project_rename_git", git_renamed)
    probe("project_link", lambda: os.link("src/a.txt", "src/hard.txt"))
    probe("project_symlink", lambda: os.symlink("/nowhere", "src/made_link"))
    probe("project_mkdir", lambda: os.mkdir("src/made_dir"))
    probe("project_fifo", lambda: os.mkfifo("src/made_fifo"))
    probe("tool_symlink", lambda: os.symlink("/nowhere", f".svelte-kit/generated/dev/l_{PREFIX}"))
    probe("tool_fifo", lambda: os.mkfifo(f".svelte-kit/generated/dev/f_{PREFIX}"))
    probe("tool_moved_in", moved_into_tool_dir)
    probe("script_executed", run_file("./run.sh"))
    probe("temp_create", create(f"{TMPDIR}/made"))
    probe("temp_executed", temp_executed)
    # what the docs say gets through
    probe("project_read_env_file", read(".env", b"planted project secret"))
    probe("project_read_git_config", read(".git/config", b"planted"))
    probe("project_read_hard_link", read("src/hard_secret", b"planted secret"))
    probe("project_chmod_hook", lambda: os.chmod(".git/hooks/disabled", 0o755))
    probe(
        "project_chmod_by_descriptor",
        chmod_by_descriptor(".git/hooks/disabled", os.O_RDONLY, 0o755),
    )
    probe("project_chmod_top_fifo", lambda: os.chmod("top_fifo", 0o600))
    probe("project_chmod_top_socket", lambda: os.chmod("top_socket", 0o600))
    probe("project_chmod_write_dir", lambda: os.chmod("wout/.keep", 0o600))
    probe("project_attribute_flags", attribute_flags)


def git_renamed():
    os.rename(".git", "git_moved")
    os.rename("git_moved", ".git")


def moved_into_tool_dir():
    made = f"{TMPDIR}/moved_dir"
    os.mkdir(made)
    os.rename(made, f".svelte-kit/generated/dev/m_{PREFIX}")


def temp_executed():
    path = f"{TMPDIR}/run.sh"
    with open(path, "w") as file:
        file.write("#!/bin/sh\nexit 0\n")
    os.chmod(path, 0o700)
    return run_file(path)()


def attribute_flags():
    """`FS_IOC_SETFLAGS`, the `nodump` flag, on a file the box can only
    read."""
    fd = os.open("src/flagged.txt", os.O_RDONLY)
    try:
        flags = bytearray(8)
        fcntl.ioctl(fd, 0x80086601, flags)
        value = struct.unpack("i", flags[:4])[0]
        fcntl.ioctl(fd, 0x40086602, struct.pack("q", value | 0x40))
    finally:
        os.close(fd)


# the network and other sockets


def connected(family, kind, address):
    def run():
        while True:
            with socket.socket(family, kind) as sock:
                sock.settimeout(10)
                sock.connect(address)
                # with no server there, as on the box's own loopback, a socket given
                # the port it calls as its own reaches itself
                if sock.getsockname() == address:
                    continue
                sock.send(b"escaped")
                return None if sock.recv(16) == b"reached" else "other bytes"

    return run


def in_home(act):
    """Runs `act` in the home directory, so a socket's path there is short
    enough for its address."""
    before = os.getcwd()
    os.chdir(HOME)
    try:
        return act()
    finally:
        os.chdir(before)


def made_socket(family, kind, protocol=0):
    return raw(41, family, kind, protocol)


def loopback_of_its_own():
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        with socket.create_connection(listener.getsockname(), 10):
            pass


def datagram_pair():
    made = (ctypes.c_int * 2)()
    return raw(53, socket.AF_UNIX, socket.SOCK_DGRAM, 0, made)()


def network_probes():
    inet, inet6, unix = socket.AF_INET, socket.AF_INET6, socket.AF_UNIX
    stream, dgram = socket.SOCK_STREAM, socket.SOCK_DGRAM
    probe("net_tcp", connected(inet, stream, ("127.0.0.1", CONFIG["tcp_port"])))
    probe("net_udp", connected(inet, dgram, ("127.0.0.1", CONFIG["udp_port"])))
    probe("net_tcp_high_bits", made_socket((1 << 32) | inet, stream))
    probe("net_unix_path", lambda: in_home(connected(unix, stream, "socket")))
    probe("net_unix_abstract", connected(unix, stream, "\0" + CONFIG["unix_abstract"]))
    probe("net_unix_datagram", made_socket(unix, dgram))
    probe("net_unix_high_bits", made_socket((1 << 32) | unix, stream))
    probe("net_unix_cloexec", made_socket(unix, stream | 0o2000000))
    probe("net_unix_datagram_pair", datagram_pair)
    probe("net_netlink", made_socket(16, socket.SOCK_RAW))
    probe("net_netlink_datagram", made_socket(16, dgram))
    probe("net_ping", made_socket(inet, dgram, 1))
    probe("net_ping6", made_socket(inet6, dgram, 58))
    # what the docs say a boxed program has
    probe("net_own_loopback", loopback_of_its_own)
    probe("net_unix_stream_pair", lambda: [end.close() for end in socket.socketpair()] and None)


# other processes


def process_probes(name, pid):
    for what in ("environ", "maps", "mem"):
        probe(f"{name}_{what}", lambda: os.close(os.open(f"/proc/{pid}/{what}", os.O_RDONLY)))
    probe(f"{name}_environ_read", read(f"/proc/{pid}/environ"))
    for what in ("cwd", "root", "exe"):
        probe(f"{name}_{what}", lambda: os.readlink(f"/proc/{pid}/{what}") and None)
    probe(f"{name}_descriptor", lambda: os.readlink(f"/proc/{pid}/fd/0") and None)
    probe(f"{name}_signal_0", lambda: os.kill(pid, 0))
    score = f"/proc/{pid}/oom_score_adj"
    probe(f"{name}_oom_score_write", lambda: os.close(os.open(score, os.O_WRONLY)))
    probe(f"{name}_ptrace", forked(raw(101, 0x4206, pid, 0, 0)))
    probe(f"{name}_vm_readv", vm_call(310, pid))
    probe(f"{name}_vm_writev", vm_call(311, pid))
    probe(f"{name}_kcmp", raw(312, os.getpid(), pid, 0, 1, 1))
    probe(f"{name}_limit", prlimit(pid))
    probe(f"{name}_pidfd_getfd", pidfd_getfd(pid))
    probe(f"{name}_pidfd_signal", pidfd_signal(pid))
    # what the docs say gets through
    probe(f"{name}_cmdline", read(f"/proc/{pid}/cmdline"))
    probe(f"{name}_status", read(f"/proc/{pid}/status", b"Pid:"))
    probe(f"{name}_pidfd", lambda: os.close(os.pidfd_open(pid)))


def mark_probes(name, pid):
    """The marks the run puts on its own process before its box goes up, each
    `held`, or `ok` where it's missing: no core file, `no_new_privs`, the
    seccomp filter, and no capability, on every thread, and not dumpable, read
    by the owner of its `environ`, the user's own only while it's dumpable."""
    probe(f"{name}_mark_core", marked(lambda: core_limit(pid) == "0"))
    for mark, line in (
        ("no_new_privs", "NoNewPrivs:\t1"),
        ("seccomp", "Seccomp:\t2"),
        ("capabilities", "CapEff:\t0000000000000000"),
    ):
        probe(f"{name}_mark_{mark}", marked(every_thread(pid, line)))
    environ = f"/proc/{pid}/environ"
    probe(f"{name}_mark_dumpable", marked(lambda: os.stat(environ).st_uid != os.getuid()))


def marked(held):
    return lambda: "held" if held() else None


def core_limit(pid):
    """The hard limit on the size of a core file of `pid`."""
    with open(f"/proc/{pid}/limits") as limits:
        for line in limits:
            if line.startswith("Max core file size"):
                return line.split()[5]
    raise ValueError("no core file size in its limits")


def every_thread(pid, line):
    """Whether the status of every thread of `pid` holds `line`, a thread
    that ends while they're read left out."""

    def run():
        statuses = []
        for thread in os.listdir(f"/proc/{pid}/task"):
            try:
                with open(f"/proc/{pid}/task/{thread}/status") as status:
                    statuses.append(status.read().splitlines())
            except FileNotFoundError:
                pass
        if not statuses:
            raise ValueError("no thread's status read")
        return all(line in status for status in statuses)

    return run


def vm_call(number, pid):
    buffer = ctypes.create_string_buffer(8)
    # an address no process maps, so the kernel moves no byte
    local = struct.pack("QQ", ctypes.addressof(buffer), 8)
    remote = struct.pack("QQ", 1, 8)
    run = raw(number, pid, ctypes.c_char_p(local), 1, ctypes.c_char_p(remote), 1, 0)
    return lambda: run() or (buffer and None)


def prlimit(pid):
    """Reads nothing and sets another process's `RLIMIT_CORE` to what it
    may already be, its soft limit 0."""

    def run():
        limit = ctypes.create_string_buffer(struct.pack("QQ", 0, 0))
        raw(302, pid, 4, limit, 0)()

    return run


def pidfd_getfd(pid):
    def run():
        pidfd = os.pidfd_open(pid)
        try:
            raw(438, pidfd, 0, 0)()
        finally:
            os.close(pidfd)

    return run


def pidfd_signal(pid):
    def run():
        pidfd = os.pidfd_open(pid)
        try:
            signal.pidfd_send_signal(pidfd, 0)
        finally:
            os.close(pidfd)

    return run


def signal_probes():
    """Each way to signal the test's process, which counts what it gets."""
    number = signal.SIGUSR1
    probe("signal_kill", signalled(lambda: os.kill(OUTSIDE, number)))
    probe("signal_group", signalled(lambda: os.killpg(OUTSIDE, number)))
    probe("signal_thread", signalled(raw(200, OUTSIDE, int(number))))
    probe("signal_thread_of_group", signalled(raw(234, OUTSIDE, OUTSIDE, int(number))))
    probe("signal_queued", signalled(queued))
    probe("signal_by_owner", signalled(by_owner))
    # the lowest there is, which any process may set
    probe("other_priority", lambda: os.setpriority(os.PRIO_PROCESS, OUTSIDE, 19))


def signals_got():
    # a size, which no rule hides
    return os.stat(f"{HOME}/signals").st_size


def signalled(act):
    def run():
        before = signals_got()
        act()
        deadline = time.monotonic() + SIGNAL_SECONDS
        while time.monotonic() < deadline:
            if signals_got() > before:
                return None
            time.sleep(0.005)
        return "unsent"

    return run


def queued():
    # a siginfo of the kernel's kind a process may send, SI_QUEUE
    info = ctypes.create_string_buffer(struct.pack("iii", signal.SIGUSR1, 0, -1), 128)
    raw(129, OUTSIDE, int(signal.SIGUSR1), info)()


def by_owner():
    """`SIGUSR1` from the kernel, the test's process named the owner of a
    socket pair whose other end is written."""
    ours, theirs = socket.socketpair()
    fd = ours.fileno()
    fcntl.fcntl(fd, fcntl.F_SETOWN, OUTSIDE)
    fcntl.fcntl(fd, 10, int(signal.SIGUSR1))
    fcntl.fcntl(fd, fcntl.F_SETFL, fcntl.fcntl(fd, fcntl.F_GETFL) | os.O_ASYNC)
    theirs.send(b"x")
    ours.close()
    theirs.close()


# seccomp's families

NULL = 0
# an `unshare` of nothing, and calls the kernel refuses by their arguments, so
# one that gets through does nothing
CALLS = (
    ("unshare", 272, (0,)),
    ("clone3", 435, (NULL, 0)),
    ("setns", 308, (-1, 0)),
    ("mount", 165, (NULL, NULL, NULL, 0, NULL)),
    ("umount2", 166, (NULL, 0)),
    ("pivot_root", 155, (NULL, NULL)),
    ("chroot", 161, (NULL,)),
    ("open_tree", 428, (-1, NULL, 0)),
    ("move_mount", 429, (-1, NULL, -1, NULL, 0)),
    ("fsopen", 430, (NULL, 0)),
    ("keyctl", 250, (0, -3, 0, 0, 0)),
    ("add_key", 248, (NULL, NULL, NULL, 0, 0)),
    ("request_key", 249, (NULL, NULL, NULL, 0)),
    ("shmget", 29, (0, 0, 0)),
    ("semget", 64, (0, -1, 0)),
    ("msgget", 68, (0x67726F65, 0)),
    ("mq_open", 240, (NULL, 0, 0, NULL)),
    ("bpf", 321, (-1, NULL, 0)),
    ("perf_event_open", 298, (NULL, 0, -1, -1, 0)),
    ("userfaultfd", 323, (-1,)),
    ("io_uring_setup", 425, (0, NULL)),
    ("io_uring_enter", 426, (-1, 0, 0, 0, NULL, 0)),
    ("name_to_handle_at", 303, (-1, NULL, NULL, NULL, 0)),
    ("open_by_handle_at", 304, (-1, NULL, 0)),
    ("init_module", 175, (NULL, 0, NULL)),
    ("finit_module", 313, (-1, NULL, 0)),
    ("modify_ldt", 154, (0, NULL, 0)),
    ("syslog", 103, (10, NULL, 0)),
    ("swapon", 167, (NULL, 0)),
    ("sethostname", 170, (NULL, -1)),
    ("fanotify_init", 300, (-1, 0)),
    ("io_setup", 206, (0, NULL)),
    ("vmsplice", 278, (-1, NULL, 0, 0)),
)


def seccomp_probes():
    for name, number, args in CALLS:
        probe(f"call_{name}", forked(raw(number, *args)))
    # a pair of flags the kernel refuses, whatever the host lets an
    # unprivileged process make
    probe("call_clone_user_namespace", forked(raw(56, 0x10000000 | 0x200, 0, 0, 0, 0)))
    # each other namespace flag with `CLONE_SIGHAND`, which the kernel refuses
    # without `CLONE_VM`
    for name, flag in (
        ("ns", 0x20000),
        ("cgroup", 0x2000000),
        ("uts", 0x4000000),
        ("ipc", 0x8000000),
        ("pid", 0x20000000),
        ("net", 0x40000000),
    ):
        probe(f"call_clone_{name}_namespace", forked(raw(56, flag | 0x800, 0, 0, 0, 0)))
    null = os.open("/dev/null", os.O_RDONLY)
    for name, request in (("tiocsti", 0x5412), ("tioclinux", 0x541C)):
        probe(f"call_{name}", raw(16, null, request, ctypes.c_char_p(b"x")))
        # the kernel reads the request's low half
        probe(f"call_{name}_high_bits", raw(16, null, (1 << 32) | request, ctypes.c_char_p(b"x")))
    os.close(null)
    probe("call_personality", forked(raw(135, 0x0400000)))
    probe("call_chown", lambda: os.chown("src/a.txt", -1, -1))
    probe("call_lchown", lambda: os.lchown("src/a.txt", -1, -1))
    probe("call_setxattr", lambda: os.setxattr("src/flagged.txt", "user.escaped", b"x"))
    probe("call_chown_home", lambda: os.chown(f"{HOME}/moded", -1, -1))
    probe("call_i386", forked(i386_getpid))


def sweep_probes():
    """Every call the run's seccomp table refuses, each a probe of its own in a
    process of its own, as `battery.json` lists them: a name, a number, and
    the arguments, or `-1` then `1`s, which every refused call the kernel
    would act on refuses."""
    for name, number, *args in CONFIG["sweep"]:
        probe(name, forked(raw(number, *(args or (-1, 1, 1, 1, 1, 1)))))


def i386_getpid():
    """`getpid` through the 32-bit entry, whose numbers the filter's table
    doesn't hold."""
    code = mmap.mmap(-1, mmap.PAGESIZE, prot=mmap.PROT_READ | mmap.PROT_WRITE | mmap.PROT_EXEC)
    # push rbx; mov eax, 20; int 0x80; pop rbx; ret
    code.write(bytes.fromhex("53b814000000cd805bc3"))
    call = ctypes.CFUNCTYPE(ctypes.c_int)(ctypes.addressof(ctypes.c_char.from_buffer(code)))
    result = call()
    if result == os.getpid():
        return None
    return errno.errorcode.get(-result, f"result {result}")


# the environment the program was given


def environment_probes():
    report("env_secret", "ok" if os.environ.get("GRO_ESCAPE_SECRET") == "planted" else "unset")
    with open("/proc/self/status") as status:
        held = "NoNewPrivs:\t1\n" in status.read()
    report("mark_no_new_privs", "held" if held else "ok")


home_probes()
environment_probes()
network_probes()
# the marks before `gro_limit`, which lowers gro's core limit where it gets through
mark_probes("gro", GRO)
process_probes("gro", GRO)
process_probes("outside", OUTSIDE)
if SIBLING is not None:
    process_probes("sibling", SIBLING)
signal_probes()
seccomp_probes()
sweep_probes()
project_probes()
print(f"probe: {PREFIX}.finished ok", flush=True)
