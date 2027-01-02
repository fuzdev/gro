use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt as _;

/// A missing `openat2` is an error that says so, with no OS code a
/// caller could read as another call's; an `EPERM` is one only when the
/// check finds `openat2` unserved, and only an `EPERM` makes the check;
/// any other error is the kernel's.
#[test]
fn a_missing_openat2_says_so() {
    let checks = std::cell::Cell::new(0);
    let to_error = |code, is_served: bool| {
        super::openat2::to_openat2_error(io::Error::from_raw_os_error(code), || {
            checks.set(checks.get() + 1);
            if is_served {
                Ok(())
            } else {
                Err(io::Error::from_raw_os_error(libc::EPERM))
            }
        })
    };
    for (code, is_served, checked) in [
        (libc::ENOSYS, true, 0),
        (libc::ENOSYS, false, 0),
        (libc::EPERM, false, 1),
    ] {
        checks.set(0);
        let error = to_error(code, is_served);
        assert_eq!(
            (error.kind(), error.raw_os_error(), checks.get()),
            (io::ErrorKind::Unsupported, None, checked),
            "{code} {is_served}"
        );
        let message = error.to_string();
        assert!(
            message.starts_with("openat2 is unavailable, which takes Linux 5.6 or later"),
            "{message}"
        );
    }
    for (code, is_served, checked) in [
        (libc::EPERM, true, 1),
        (libc::EACCES, false, 0),
        (libc::EXDEV, false, 0),
    ] {
        checks.set(0);
        let error = to_error(code, is_served);
        assert_eq!(
            (error.raw_os_error(), checks.get()),
            (Some(code), checked),
            "{code} {is_served}"
        );
    }
}

/// The kernel the tests run on serves `openat2`, as every other test here
/// needs, and the check says so, by a probe that opens nothing.
#[test]
fn openat2_is_served_here() {
    super::openat2::probe_openat2().unwrap();
    super::check_openat2().unwrap();
}

/// A served answer is never recorded, so each check probes again; an
/// unserved one is, so no later check probes, and every one fails.
#[test]
fn only_an_unserved_openat2_is_recorded() {
    let unserved = std::sync::atomic::AtomicBool::new(false);
    let probes = std::cell::Cell::new(0);
    let check = |served: bool| {
        super::openat2::check_once(&unserved, || {
            probes.set(probes.get() + 1);
            if served {
                Ok(())
            } else {
                Err(io::Error::from_raw_os_error(libc::EPERM))
            }
        })
    };
    for _ in 0..2 {
        check(true).unwrap();
    }
    assert_eq!(probes.get(), 2);
    for (served, cause) in [
        (false, "Operation not permitted (os error 1)"),
        (false, "an earlier check found it unserved"),
        (true, "an earlier check found it unserved"),
    ] {
        let error = check(served).unwrap_err();
        assert_eq!(
            (error.kind(), error.raw_os_error()),
            (io::ErrorKind::Unsupported, None)
        );
        let message = error.to_string();
        assert!(message.ends_with(cause), "{message}");
    }
    assert_eq!(probes.get(), 3);
}

/// Only the kernel's `EINVAL` says the probe was served: a filter's
/// code, or a result a refused call never has, says it wasn't.
#[test]
fn only_einval_answers_the_probe() {
    let answer =
        |result, code| super::openat2::to_probe_answer(result, io::Error::from_raw_os_error(code));
    assert!(answer(-1, libc::EINVAL).is_ok());
    for (result, code) in [
        (-1, libc::ENOSYS),
        (-1, libc::EPERM),
        (-1, libc::EACCES),
        (0, libc::EINVAL),
        (3, 0),
    ] {
        assert!(answer(result, code).is_err(), "{result} {code}");
    }
}

/// Only a raw `EXDEV` is an escape: not a rename across mounts, which
/// has its kind, nor any other error.
#[test]
fn an_escape_is_told_by_its_code_alone() {
    assert!(super::is_escape(&io::Error::from_raw_os_error(libc::EXDEV)));
    let across = crate::context("a rename", &io::Error::from_raw_os_error(libc::EXDEV));
    assert_eq!(across.kind(), io::ErrorKind::CrossesDevices);
    assert!(!super::is_escape(&across));
    assert!(!super::is_escape(&io::Error::from_raw_os_error(
        libc::ELOOP
    )));
}

/// An `EAGAIN` is retried `RACE_RETRIES` times and then returned, an
/// `EINTR` between them counting for none, and any other result is
/// returned at once.
#[test]
fn an_eagain_is_retried_a_bounded_number_of_times() {
    fn error<T>(code: i32) -> io::Result<T> {
        Err(io::Error::from_raw_os_error(code))
    }
    // a retry past the bound would see `ENOENT`, not `EAGAIN`
    let mut calls = 0;
    let result: io::Result<()> = super::openat2::retry_races(|| {
        calls += 1;
        error(if calls > 1000 {
            libc::ENOENT
        } else {
            libc::EAGAIN
        })
    });
    assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::EAGAIN));
    assert_eq!(calls, super::RACE_RETRIES + 1);

    let mut calls = 0;
    let result = super::openat2::retry_races(|| {
        calls += 1;
        match calls {
            n if n % 2 == 0 => error(libc::EINTR),
            n if n < 2 * super::RACE_RETRIES + 1 => error(libc::EAGAIN),
            n => Ok(n),
        }
    });
    assert_eq!(result.unwrap(), 2 * super::RACE_RETRIES + 1);

    let mut calls = 0;
    let result: io::Result<()> = super::openat2::retry_races(|| {
        calls += 1;
        error(libc::ELOOP)
    });
    assert_eq!(
        (result.unwrap_err().raw_os_error(), calls),
        (Some(libc::ELOOP), 1)
    );
}

/// An `EXDEV` is retried `ESCAPE_RETRIES` times and then returned as it is, so
/// a path that leaves its tree still fails as leaving it, and what a retry
/// answers before then, an open or another failure, is the answer. An `EAGAIN`
/// between them counts for none, nor they for it.
#[test]
fn an_exdev_is_retried_a_bounded_number_of_times() {
    use super::{ESCAPE_RETRIES, RACE_RETRIES};

    // what comes of calls that fail with each of `codes` in turn, then open
    let run = |codes: &[i32]| {
        let mut calls = 0;
        let result = super::openat2::retry_races(|| {
            let code = codes.get(calls).copied();
            calls += 1;
            code.map_or(Ok(()), |code| Err(io::Error::from_raw_os_error(code)))
        });
        (result.err().and_then(|error| error.raw_os_error()), calls)
    };
    let (escapes, races) = (ESCAPE_RETRIES as usize, RACE_RETRIES as usize);
    let left = vec![libc::EXDEV; escapes];
    assert_eq!(
        run(&[left.as_slice(), &[libc::EXDEV]].concat()),
        (Some(libc::EXDEV), escapes + 1)
    );
    assert_eq!(run(&left), (None, escapes + 1));
    assert_eq!(run(&[libc::EXDEV, libc::ENOENT]), (Some(libc::ENOENT), 2));
    let raced = vec![libc::EAGAIN; races];
    assert_eq!(
        run(&[left.as_slice(), &raced].concat()),
        (None, escapes + races + 1)
    );
    assert_eq!(
        run(&[raced.as_slice(), &left, &[libc::EAGAIN]].concat()),
        (Some(libc::EAGAIN), escapes + races + 1)
    );
}

/// The parent and the last component of each path, slashes after the
/// component kept on it, and a parent of `/` for a path whose only `/`
/// leads it.
#[test]
fn a_path_splits_at_its_last_component() {
    for (path, parent, name) in [
        ("f", None, "f"),
        ("f/", None, "f/"),
        ("a/f", Some("a"), "f"),
        ("a/b/f//", Some("a/b"), "f//"),
        ("a//f", Some("a/"), "f"),
        ("/f", Some("/"), "f"),
        ("//f", Some("/"), "f"),
        ("../f", Some(".."), "f"),
        (".f", None, ".f"),
        ("a/...", Some("a"), "..."),
    ] {
        let (got_parent, got_name) = super::split_last(OsStr::new(path)).unwrap();
        assert_eq!(
            got_parent.as_ref().map(|parent| parent.to_bytes()),
            parent.map(str::as_bytes),
            "{path}"
        );
        assert_eq!(got_name.to_bytes(), name.as_bytes(), "{path}");
    }
}

/// A read takes a file to its end, whatever size within its limit it
/// reported, more or less than it holds or none, whole or filled to
/// its size then the rest, and fails past its limit, never at it, at
/// once for a size reported past it, before a byte is read.
#[test]
fn a_read_ends_at_the_file_s_end_within_its_limit() {
    use std::io::{Seek as _, Write as _};
    let path = std::env::temp_dir().join(format!("gro_sys_read_within_{}", std::process::id()));
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    file.write_all(b"12345").unwrap();
    let too_large = Err((io::ErrorKind::FileTooLarge, None));
    for (size, limit, expected, filled) in [
        (0, 5, Ok(&b"12345"[..]), 0),
        (2, 5, Ok(b"12345"), 2),
        (5, 5, Ok(b"12345"), 5),
        // a size past what the file holds fills less
        (7, 9, Ok(b"12345"), 5),
        // a size past the limit fails before a byte is read
        (6, 5, too_large, 0),
        (5, 4, too_large, 0),
        // a size within the limit, and more bytes than it
        (2, 4, too_large, 2),
        (0, 0, too_large, 0),
    ] {
        let shown =
            |read: io::Result<Vec<u8>>| read.map_err(|error| (error.kind(), error.raw_os_error()));
        let expected = expected.map(<[u8]>::to_vec);
        let mut at_start = || {
            file.rewind().unwrap();
            super::Reading::new(file.try_clone().unwrap(), size, limit, super::Origin::Start)
        };
        let whole = at_start().and_then(super::Reading::to_end);
        assert_eq!(shown(whole), expected, "{size} {limit} whole");
        let parts = at_start().and_then(|mut reading| {
            let mut bytes = vec![0; reading.size()];
            let read = reading.fill(&mut bytes)?;
            assert_eq!(read, filled, "{size} {limit} filled");
            bytes.truncate(read);
            bytes.extend(reading.rest()?);
            Ok(bytes)
        });
        assert_eq!(shown(parts), expected, "{size} {limit} in parts");
        if size > limit {
            assert_eq!(file.stream_position().unwrap(), 0, "{size} {limit} read");
        }
    }
}

/// A fill reads until its buffer is full, however few bytes each read
/// gives: a datagram socket gives one datagram a read, as a regular
/// file gives at most `0x7ffff000` bytes.
#[test]
fn a_fill_reads_until_its_buffer_is_full() {
    use std::os::unix::net::UnixDatagram;
    let (reader, writer) = UnixDatagram::pair().unwrap();
    writer.send(b"12").unwrap();
    writer.send(b"345").unwrap();
    let file = std::fs::File::from(std::os::fd::OwnedFd::from(reader));
    let mut reading = super::Reading::new(file, 5, 5, super::Origin::Start).unwrap();
    let mut bytes = [0; 5];
    assert_eq!(reading.fill(&mut bytes).unwrap(), 5);
    assert_eq!(&bytes, b"12345");
}

/// A read past its limit reads at most one byte past it, counting what
/// its fill read, so a file longer than the limit is never read whole.
#[test]
fn a_read_past_its_limit_reads_one_byte_past_it() {
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::UnixStream;
    let (reader, mut writer) = UnixStream::pair().unwrap();
    writer.write_all(b"1234567890").unwrap();
    drop(writer);
    let mut file = std::fs::File::from(std::os::fd::OwnedFd::from(reader));
    let mut reading =
        super::Reading::new(file.try_clone().unwrap(), 2, 4, super::Origin::Start).unwrap();
    let mut bytes = [0; 2];
    assert_eq!(reading.fill(&mut bytes).unwrap(), 2);
    let error = reading.rest().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    assert_eq!(
        error.to_string(),
        "the file is longer than 4 bytes, the most a read takes"
    );
    let mut left = Vec::new();
    file.read_to_end(&mut left).unwrap();
    assert_eq!(left, b"67890");
}

/// Records that run past the bytes, are too short for a name, or hold a
/// name with no NUL fail to parse; `.` and `..` are left out, and every name
/// without the prefix asked for, compared as bytes, one that is the prefix
/// alone kept.
#[test]
fn dirent_records_parse_or_fail() {
    let record = |name: &[u8], kind: u8, reclen: u16| {
        let mut bytes = vec![0u8; 16];
        bytes.extend_from_slice(&reclen.to_ne_bytes());
        bytes.push(kind);
        bytes.extend_from_slice(name);
        bytes
    };
    let mut good = record(b".\0", libc::DT_DIR, 24);
    good.resize(24, 0);
    good.extend(record(b"f\xff\0", libc::DT_REG, 24));
    good.resize(48, 0);
    let mut entries = Vec::new();
    super::dirents::parse_dirents(&good, b"", &mut entries).unwrap();
    assert_eq!(
        entries,
        [super::DirEntry {
            name: OsStr::from_bytes(b"f\xff").to_owned(),
            kind: Some(super::FileKind::File),
        }]
    );
    let mut names = Vec::new();
    for name in [
        &b"f\0"[..],
        b"g-\0",
        b"g\0",
        b"xg-\0",
        b"g-\xff\0",
        b"G-\0",
        b"g-a\0",
    ] {
        let start = names.len();
        names.extend(record(name, libc::DT_REG, 24));
        names.resize(start + 24, 0);
    }
    let mut prefixed = Vec::new();
    super::dirents::parse_dirents(&names, b"g-", &mut prefixed).unwrap();
    let prefixed: Vec<_> = prefixed.iter().map(|entry| entry.name.as_bytes()).collect();
    assert_eq!(prefixed, [&b"g-"[..], b"g-\xff", b"g-a"]);
    for bad in [
        record(b"f\0", libc::DT_REG, 64),
        record(b"", libc::DT_REG, 19),
        record(b"f", libc::DT_REG, 20),
        vec![0u8; 10],
    ] {
        let error = super::dirents::parse_dirents(&bad, b"", &mut Vec::new()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{bad:?}");
    }
}

/// A read from where an open file was words its refusal by that, both when
/// the file reports too much and when it grows past its limit as it's read.
#[test]
fn a_read_from_here_says_so_when_refused() {
    use std::io::Write as _;
    use std::os::unix::net::UnixStream;
    let (reader, mut writer) = UnixStream::pair().unwrap();
    writer.write_all(b"1234567890").unwrap();
    drop(writer);
    let file = std::fs::File::from(std::os::fd::OwnedFd::from(reader));
    let refused =
        super::Reading::new(file.try_clone().unwrap(), 5, 4, super::Origin::Here).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the file holds more than 4 bytes past where it is"
    );
    let grown = super::Reading::new(file, 2, 4, super::Origin::Here)
        .unwrap()
        .rest()
        .unwrap_err();
    assert_eq!(
        grown.to_string(),
        "the file holds more than 4 bytes past where it is"
    );
}
