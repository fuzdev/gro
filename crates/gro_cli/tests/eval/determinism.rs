//! `determinism: deny`: the refused operations, the absent timers, and the time
//! zone.

use std::process::Command;

use serde_json::json;

use crate::support::{Scratch, deny_refusal};
use crate::{driven, eval, eval_with, parse, spawn, wrapped_command};

/// Each operation `determinism: deny` refuses throws its refusal, naming
/// it and the reason, and no way back to its original runs: not its
/// descriptor, its prototype or constructor, `Reflect`, a subclass,
/// deleting the replacement, or (for the formatters) passing `undefined`
/// for the date. `Blob`, `File`, the object URLs, `FormData`, `Headers`, `Request`, and
/// `Response` are absent. What's kept still works, with each replaced member's
/// attributes, and the stand-ins are inert.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn determinism_deny_refuses_each_entry_and_keeps_no_original() {
    let run = eval(&["deny.js"]);
    assert_eq!(run.code, 0, "{}\n{}", run.stdout, run.stderr);
    let value = &run.envelope["value"];
    let mut entries = vec![
        ("Math.random", "Math.random()", "random"),
        (
            "crypto.getRandomValues",
            "crypto.getRandomValues()",
            "random",
        ),
        ("crypto.randomUUID", "crypto.randomUUID()", "random"),
        ("performance.now", "performance.now()", "clock"),
        ("performance.mark", "performance.mark()", "clock"),
        ("performance.measure", "performance.measure()", "clock"),
        ("performance.toJSON", "performance.toJSON()", "clock"),
        ("performance.timeOrigin", "performance.timeOrigin", "clock"),
        ("Date()", "Date()", "clock"),
        ("new Date()", "new Date()", "clock"),
        ("Date.now", "Date.now()", "clock"),
        (
            "Intl.DateTimeFormat format",
            "Intl.DateTimeFormat format() with no date",
            "clock",
        ),
        (
            "Intl.DateTimeFormat formatToParts",
            "Intl.DateTimeFormat formatToParts() with no date",
            "clock",
        ),
        ("AbortSignal.timeout", "AbortSignal.timeout()", "timer"),
        (
            "Atomics.waitAsync",
            "Atomics.waitAsync() with a timeout",
            "timer",
        ),
    ];
    let temporal = [
        ("Temporal.Now.instant", "Temporal.Now.instant()", "clock"),
        (
            "Temporal.Now.timeZoneId",
            "Temporal.Now.timeZoneId()",
            "machine",
        ),
        (
            "Temporal.Now.plainDateTimeISO",
            "Temporal.Now.plainDateTimeISO()",
            "clock",
        ),
        (
            "Temporal.Now.zonedDateTimeISO",
            "Temporal.Now.zonedDateTimeISO()",
            "clock",
        ),
        (
            "Temporal.Now.plainDateISO",
            "Temporal.Now.plainDateISO()",
            "clock",
        ),
        (
            "Temporal.Now.plainTimeISO",
            "Temporal.Now.plainTimeISO()",
            "clock",
        ),
    ];
    entries.extend(temporal);
    for (entry, shown, why) in &entries {
        assert_eq!(
            value[entry],
            json!({"refused": deny_refusal(shown, why), "recovered": []}),
            "{entry}"
        );
    }
    // the fixture tried exactly these, so a new entry needs a line here
    let mut tried: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .filter(|key| !["deleted", "absent", "kept", "inert"].contains(key))
        .collect();
    tried.sort_unstable();
    let mut expected: Vec<&str> = entries.iter().map(|(entry, ..)| *entry).collect();
    expected.sort_unstable();
    assert_eq!(tried, expected);
    assert_eq!(value["deleted"], json!([]));
    assert_eq!(
        value["absent"],
        json!([
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            false,
            false,
            false,
            false,
            false,
            false
        ])
    );
    assert_eq!(
        value["kept"],
        json!({
            "date": "1970-01-01T00:00:00.000Z",
            "utc": 1_767_225_600_000_u64,
            "parse": 1_767_225_600_000_u64,
            "format": "1/1/1970",
            "instanceof": true,
            "date_name": "Date/7",
            "wait_async_now": "not-equal",
            "wait_async_zero": "timed-out",
            "attributes": ["true/false/true", "true/false/true", "undefined/false/true"],
        })
    );
    assert_eq!(
        value["inert"],
        json!({
            "deref": true,
            "weak_ref_tag": "[object WeakRef]",
            "registry_tag": "[object FinalizationRegistry]",
            "unregister": true,
            "weak_ref_refuses": "invalid value used as a weak reference target",
            "console_time": "time/timeLog/timeEnd",
        })
    );
    // the console's timers printed nothing
    assert!(run.stderr.is_empty(), "{}", run.stderr);
}

/// The stand-ins for `Intl.DateTimeFormat`'s formatters have the originals'
/// name, length, and constructibility, on either engine: each a method with
/// no `prototype` that can't be constructed, and given a date each formats
/// it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_formatter_stand_ins_are_shaped_as_the_originals() {
    let shape = |name: &str, length: u32| json!({"name": name, "length": length, "prototype": false, "constructible": false});
    let expected = json!({
        "get_format": shape("get format", 0),
        "format": shape("", 1),
        "format_to_parts": shape("formatToParts", 1),
        "formatted": ["1/1/1970", 5],
    });
    for jit in [&[][..], &["--jit"]] {
        eval(&[&["formatter_stand_ins.js"][..], jit].concat()).assert_value(&expected);
    }
}

/// The driver, evaluated before any of the module's code, already sees the
/// refusals and no timers.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_driver_sees_determinism_deny() {
    driven("value.js", "deny.js").assert_value(&json!({
        "random": "Math.random() is refused in eval (random)",
        "now": "Date.now() is refused in eval (clock)",
        "date": "new Date() is refused in eval (clock)",
        "performance": "performance.now() is refused in eval (clock)",
        "timers": ["undefined", "undefined", "undefined", "undefined"],
    }));
}

/// The timers are absent, `AbortSignal.timeout` refuses, and `Atomics.wait`
/// can't block the main thread.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn no_timer_is_reachable() {
    eval(&["timers.js"]).assert_value(&json!({
        "globals": ["undefined", "undefined", "undefined", "undefined"],
        "abort_signal_timeout": format!(
            "Error: {}",
            deny_refusal("AbortSignal.timeout()", "timer")
        ),
        "atomics_wait": "TypeError: Atomics.wait cannot be called in this context",
    }));
}

/// The time zone is UTC whatever the host's: `Date`, `Intl`, and
/// `Temporal` read UTC under any `TZ`, an unknown or empty one among them,
/// and with `TZ` unset, where ICU would take the zone `/etc/localtime`
/// links to (here one laid over it in a private mount namespace, so a host
/// whose zone is UTC, as CI's is, still tells). The `TZ` rows pin the
/// cleared environment, which drops `TZ` before ICU reads it; the unset
/// row alone pins the zone eval sets itself.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_time_zone_is_utc_whatever_the_host_s() {
    let utc = json!({
        "date": "Thu Jan 01 1970 00:00:00 GMT+0000 (Coordinated Universal Time)",
        "offset": 0,
        "intl": "UTC",
        "local": "1/1/1970, 12:00:00 AM",
        "instant_local": "1/1/1970, 12:00:00 AM",
    });
    for zone in [
        "UTC",
        "America/New_York",
        "Asia/Tokyo",
        "Etc/GMT",
        "Africa/Abidjan",
        "XYZ",
        "/nonexistent/zone",
        "",
    ] {
        let run = eval_with(&["time_zone.js"], None, &[("TZ", zone)]);
        assert_eq!(run.envelope["value"], utc, "{zone:?}: {}", run.stdout);
    }
    let scratch = Scratch::new("unset_tz", &[("etc/localtime", "")]);
    let etc = scratch.0.join("etc");
    std::fs::remove_file(etc.join("localtime")).unwrap();
    std::os::unix::fs::symlink("/usr/share/zoneinfo/Asia/Tokyo", etc.join("localtime")).unwrap();
    let mut unshare = Command::new("unshare");
    unshare
        .args([
            "-rm",
            "sh",
            "-c",
            r#"mount -t overlay overlay -o "lowerdir=$1:/etc" /etc && shift && exec "$@""#,
            "sh",
        ])
        .arg(&etc);
    let mut command = wrapped_command(unshare, &["time_zone.js"]);
    command.env_remove("TZ");
    let output = spawn(command, None);
    // the namespaces are the case's setup, which a host may refuse (a
    // sysctl, AppArmor, a container's seccomp filter) before gro starts:
    // the case fails naming that, not as an eval in another zone
    assert!(
        !(output.stdout.is_empty()
            && (output.stderr.starts_with("unshare: ") || output.stderr.starts_with("mount: "))),
        "this case needs unprivileged user and mount namespaces, and an overlay mount in them, \
         which this host refused before fgro started:\n{}",
        output.stderr
    );
    let run = parse(output);
    assert_eq!(run.envelope["value"], utc, "{}", run.stdout);
}
