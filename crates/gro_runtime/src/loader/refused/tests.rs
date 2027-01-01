use super::{
    FsHolder, FsNeed, MAX_LISTED_MESSAGE, MAX_LISTED_REFUSALS, NameKind, NeededGrant, NetNeed,
    NetNeeds, NotGranted, PackageNetNeed, Refusal, Refusals, RefusedBy, SpawnNeed,
};

/// A name a narrowed env handle refused, which no grant would allow.
const NARROWED: NotGranted = NotGranted::Env { needed: false };

/// A name env's root handle refused, which a grant of it would allow.
const ROOT: NotGranted = NotGranted::Env { needed: true };

/// The project's fs refusal that needed `need`.
const fn fs(need: Option<FsNeed>) -> NotGranted {
    NotGranted::Fs {
        need,
        holder: FsHolder::Project,
    }
}

/// The first refusals are listed in order, a retry of a listed one
/// changes nothing, and each one past the listed, a retry included, is
/// counted.
#[test]
fn the_first_distinct_refusals_are_listed_and_the_rest_counted() {
    let mut refused = Refusals::default();
    assert!(refused.is_empty());
    let messages: Vec<String> = (0..MAX_LISTED_REFUSALS + 2)
        .map(|i| format!("cannot resolve 'ext:{i}'"))
        .collect();
    for message in &messages[..MAX_LISTED_REFUSALS] {
        refused.record_import(message);
        refused.record_import(message);
    }
    assert!(!refused.is_empty());
    assert_eq!(refused.messages(), messages[..MAX_LISTED_REFUSALS]);
    assert_eq!(refused.unlisted, 0);
    for message in &messages[MAX_LISTED_REFUSALS..] {
        refused.record_import(message);
        refused.record_import(message);
    }
    // a listed one retried once the list is full still isn't counted
    refused.record_import(&messages[0]);
    assert_eq!(refused.messages(), messages[..MAX_LISTED_REFUSALS]);
    assert_eq!(refused.unlisted, 4);
}

/// A message at the bound is listed whole, and a longer one cut at a
/// character boundary at or below it, marked with its whole length;
/// two with one head and one length are one listing, and a longer one
/// with that head is another.
#[test]
fn a_long_message_is_cut_and_marked_with_its_length() {
    let mut refused = Refusals::default();
    let whole = "a".repeat(MAX_LISTED_MESSAGE);
    refused.record_import(&whole);
    // 'é' is two bytes, so a cut at the bound falls inside the last one
    refused.record_import(&format!("b{}", "é".repeat(MAX_LISTED_MESSAGE / 2)));
    let head = "c".repeat(MAX_LISTED_MESSAGE);
    refused.record_import(&format!("{head}x"));
    refused.record_import(&format!("{head}y"));
    refused.record_import(&format!("{head}xy"));
    assert_eq!(
        refused.messages(),
        [
            whole,
            format!(
                "b{}… ({} bytes)",
                "é".repeat(MAX_LISTED_MESSAGE / 2 - 1),
                MAX_LISTED_MESSAGE + 1
            ),
            format!("{head}… ({} bytes)", MAX_LISTED_MESSAGE + 1),
            format!("{head}… ({} bytes)", MAX_LISTED_MESSAGE + 2),
        ]
    );
    assert_eq!(refused.unlisted, 0);
}

/// Unlisting drops the one listing with the message, a long one's by
/// its cut text, and only by its whole text.
#[test]
fn a_refusal_is_unlisted_by_its_message() {
    let mut refused = Refusals::default();
    for i in 0..MAX_LISTED_REFUSALS {
        refused.record_import(&format!("refused {i}"));
    }
    refused.unlist("TypeError", "refused 1");
    refused.unlist("TypeError", "refused");
    assert_eq!(refused.messages().len(), MAX_LISTED_REFUSALS - 1);
    assert!(!refused.messages().contains(&"refused 1"));

    let mut refused = Refusals::default();
    let long = "c".repeat(MAX_LISTED_MESSAGE + 1);
    refused.record_import(&long);
    refused.unlist("TypeError", &long);
    assert!(refused.is_empty());

    // with none listed, the counted ones are still refusals
    let refused = Refusals {
        unlisted: 1,
        ..Refusals::default()
    };
    assert!(!refused.is_empty());
}

/// Once a refusal was counted, not listed, unlisting drops nothing,
/// since the uncaught one may be the counted one, and a listed refusal
/// of its class and message another the program caught.
#[test]
fn nothing_is_unlisted_once_a_refusal_was_counted() {
    let mut refused = Refusals::default();
    for i in 0..MAX_LISTED_REFUSALS - 1 {
        refused.record_import(&format!("refused {i}"));
    }
    refused.record_not_granted(fs(Some(FsNeed::OpenDir)), "/a");
    refused.record_not_granted(fs(None), "/a");
    assert_eq!(refused.unlisted, 1);
    refused.unlist("FsError", "not_granted: /a");
    refused.unlist("TypeError", "refused 0");
    assert_eq!(refused.listed.len(), MAX_LISTED_REFUSALS);
    assert_eq!(
        refused.listed[MAX_LISTED_REFUSALS - 1].by,
        RefusedBy::Fs(Some(FsNeed::OpenDir))
    );
}

/// An import's refusal and an op's are two listings even when their
/// messages are the same text, each counted in the one bound, and each
/// unlisted only as its own class's error.
#[test]
fn an_import_s_refusal_and_an_op_s_share_the_record_apart() {
    let mut refused = Refusals::default();
    refused.record_not_granted(NARROWED, "HOME");
    refused.record_import("not_granted: HOME");
    refused.record_not_granted(NARROWED, "HOME");
    assert_eq!(
        refused
            .listed
            .iter()
            .map(|listed| listed.by)
            .collect::<Vec<_>>(),
        [RefusedBy::Env, RefusedBy::Import]
    );
    refused.unlist("TypeError", "not_granted: HOME");
    assert_eq!(
        refused
            .listed
            .iter()
            .map(|listed| listed.by)
            .collect::<Vec<_>>(),
        [RefusedBy::Env]
    );
    refused.unlist("EnvError", "not_granted: HOME");
    assert!(refused.is_empty());
    refused.record_not_granted(NARROWED, "HOME");
    refused.record_import("not_granted: HOME");
    for i in 0..MAX_LISTED_REFUSALS {
        refused.record_not_granted(NARROWED, &format!("N{i}"));
    }
    assert_eq!(refused.listed.len(), MAX_LISTED_REFUSALS);
    assert_eq!(refused.unlisted, 2);
}

/// Each refusal's error is of its family's class, an fs one's whatever
/// it needed, and an import's a `TypeError`.
#[test]
fn a_refusal_s_error_is_its_family_s_class() {
    assert_eq!(RefusedBy::Import.error(), "TypeError");
    assert_eq!(RefusedBy::Env.error(), "EnvError");
    assert_eq!(RefusedBy::Net(None).error(), "NetError");
    for need in [
        None,
        Some(FsNeed::Read),
        Some(FsNeed::LinkTarget),
        Some(FsNeed::Write),
        Some(FsNeed::OpenDir),
        Some(FsNeed::Temp),
    ] {
        assert_eq!(RefusedBy::Fs(need).error(), "FsError");
    }
}

/// A host module's refusal is listed with the message its error
/// carries, `not_granted: target`, by which the run's uncaught one is
/// unlisted.
#[test]
fn a_refused_call_s_message_is_not_granted_and_its_target() {
    let mut refused = Refusals::default();
    refused.record_not_granted(ROOT, "HOME");
    refused.record_not_granted(fs(Some(FsNeed::Read)), "/a b");
    assert_eq!(
        refused.messages(),
        ["not_granted: HOME", "not_granted: /a b"]
    );
    refused.unlist("EnvError", "not_granted: HOME");
    refused.unlist("FsError", "not_granted: /a b");
    assert!(refused.is_empty());
}

/// An fs refusal is listed with the kind of grant it needed, and two of
/// one path are one listing only when they needed the same kind, or
/// both none; an env refusal keeps no kind, whatever it needed.
#[test]
fn an_fs_refusal_is_listed_with_the_kind_it_needed() {
    let mut refused = Refusals::default();
    let (read, write) = (fs(Some(FsNeed::Read)), fs(Some(FsNeed::Write)));
    refused.record_not_granted(read.clone(), "/a");
    refused.record_not_granted(write.clone(), "/a");
    refused.record_not_granted(read, "/a");
    refused.record_not_granted(fs(None), "/a");
    refused.record_not_granted(fs(Some(FsNeed::OpenDir)), "/a");
    refused.record_not_granted(write, "/a");
    refused.record_not_granted(fs(None), "/a");
    refused.record_not_granted(ROOT, "A");
    refused.record_not_granted(NARROWED, "A");
    assert_eq!(
        refused
            .listed
            .iter()
            .map(|listed| listed.by)
            .collect::<Vec<_>>(),
        [
            RefusedBy::Fs(Some(FsNeed::Read)),
            RefusedBy::Fs(Some(FsNeed::Write)),
            RefusedBy::Fs(None),
            RefusedBy::Fs(Some(FsNeed::OpenDir)),
            RefusedBy::Env,
        ]
    );
    assert_eq!(refused.unlisted, 0);
}

/// An uncaught `FsError` whose message more than one listed refusal
/// carries, of one path with different needs, unlists none of them,
/// and one whose message only one carries unlists that one.
#[test]
fn an_fs_refusal_shared_by_needs_stays_listed() {
    let mut refused = Refusals::default();
    refused.record_not_granted(fs(Some(FsNeed::OpenDir)), "/a");
    refused.record_not_granted(fs(None), "/a");
    refused.record_not_granted(fs(Some(FsNeed::Read)), "/b");
    refused.unlist("FsError", "not_granted: /a");
    assert_eq!(
        refused
            .listed
            .iter()
            .map(|listed| (listed.message.as_str(), listed.by))
            .collect::<Vec<_>>(),
        [
            ("not_granted: /a", RefusedBy::Fs(Some(FsNeed::OpenDir))),
            ("not_granted: /a", RefusedBy::Fs(None)),
            ("not_granted: /b", RefusedBy::Fs(Some(FsNeed::Read))),
        ]
    );
    refused.unlist("FsError", "not_granted: /b");
    assert_eq!(refused.messages(), ["not_granted: /a", "not_granted: /a"]);
}

/// The grant a refused call needed, by its name for `env`.
fn needs(value: &str) -> NeededGrant {
    NeededGrant::Env(value.to_owned())
}

/// The grants refused calls needed are kept distinct, in the order each
/// was first needed, a retry's and an unlisted refusal's included, the
/// variables up to the bound, each name at most the message bound long,
/// and one past either marks that there are more; the fs kinds always,
/// past the variables' bound too; a refusal needing none adds none,
/// and unlisting a refusal keeps its grant.
#[test]
fn the_grants_refused_calls_needed_are_kept_apart_and_bounded() {
    let mut refused = Refusals::default();
    refused.record_import("cannot import");
    refused.record_not_granted(NARROWED, "NARROWED");
    refused.record_not_granted(fs(None), "/n");
    assert!(refused.needed.is_empty());
    assert!(refused.more_names.is_empty());
    refused.record_not_granted(ROOT, "B");
    refused.record_not_granted(ROOT, "A");
    refused.record_not_granted(ROOT, "B");
    refused.unlist("EnvError", "not_granted: A");
    assert_eq!(refused.needed, [needs("B"), needs("A")]);
    assert!(refused.more_names.is_empty());
    // one exactly the bound long is kept, one longer marks more
    let longest = "L".repeat(MAX_LISTED_MESSAGE);
    refused.record_not_granted(ROOT, &longest);
    assert!(refused.more_names.is_empty());
    refused.record_not_granted(ROOT, &format!("{longest}M"));
    assert_eq!(refused.more_names, [NameKind::Env]);
    assert_eq!(refused.needed.len(), 3);
    let mut refused = Refusals::default();
    for i in 0..MAX_LISTED_REFUSALS {
        refused.record_not_granted(ROOT, &format!("N{i}"));
    }
    assert!(refused.more_names.is_empty());
    // a kept one again past the bound is no more
    refused.record_not_granted(ROOT, "N0");
    assert!(refused.more_names.is_empty());
    refused.record_not_granted(ROOT, "X");
    assert_eq!(refused.more_names, [NameKind::Env]);
    assert_eq!(refused.needed.len(), MAX_LISTED_REFUSALS);
    assert_eq!(refused.needed[0], needs("N0"));
    // the fs kinds past the variables' bound, each once
    for (path, need) in [
        ("/a", FsNeed::Write),
        ("/b", FsNeed::Read),
        ("/c", FsNeed::Write),
        ("/d", FsNeed::OpenDir),
        ("/e", FsNeed::Read),
    ] {
        refused.record_not_granted(fs(Some(need)), path);
    }
    assert_eq!(
        refused.needed[MAX_LISTED_REFUSALS..],
        [
            NeededGrant::Fs(FsNeed::Write),
            NeededGrant::Fs(FsNeed::Read),
            NeededGrant::Fs(FsNeed::OpenDir)
        ]
    );
    // and none takes a variable's room
    let mut refused = Refusals::default();
    refused.record_not_granted(fs(Some(FsNeed::Read)), "/a");
    for i in 0..MAX_LISTED_REFUSALS {
        refused.record_not_granted(ROOT, &format!("N{i}"));
    }
    assert!(refused.more_names.is_empty());
    assert_eq!(refused.needed.len(), MAX_LISTED_REFUSALS + 1);
}
/// A spawn refusal is listed by the program it names, the grant it
/// needed kept apart, a program's or a variable's, each kind of name
/// bounded on its own, so neither takes the other's room or an env
/// name's, and one past its bound marks that kind alone.
#[test]
fn a_spawn_refusal_keeps_its_need_apart_and_bounded_by_kind() {
    let mut refused = Refusals::default();
    let run = |name: &str| NotGranted::Spawn(Some(SpawnNeed::Program(name.to_owned())));
    let run_env = |name: &str| NotGranted::Spawn(Some(SpawnNeed::Forward(vec![name.to_owned()])));
    refused.record_not_granted(run("git"), "git");
    refused.record_not_granted(run_env("CARGO_HOME"), "cargo");
    refused.record_not_granted(NotGranted::Spawn(None), "tool");
    assert_eq!(
        refused.messages(),
        [
            "not_granted: git",
            "not_granted: cargo",
            "not_granted: tool"
        ]
    );
    assert!(
        refused
            .listed
            .iter()
            .all(|listed| listed.by == RefusedBy::Spawn)
    );
    assert_eq!(RefusedBy::Spawn.error(), "SpawnError");
    assert_eq!(
        refused.needed,
        [
            NeededGrant::Run("git".to_owned()),
            NeededGrant::RunEnv("CARGO_HOME".to_owned())
        ]
    );
    for i in 0..MAX_LISTED_REFUSALS {
        refused.record_not_granted(run(&format!("p{i}")), "p");
        refused.record_not_granted(ROOT, &format!("V{i}"));
    }
    assert_eq!(refused.more_names, [NameKind::Run]);
    refused.record_not_granted(run_env("X"), "x");
    assert_eq!(refused.more_names, [NameKind::Run]);
    refused.record_not_granted(ROOT, "W");
    assert_eq!(refused.more_names, [NameKind::Run, NameKind::Env]);
    let kept = |kind: fn(&NeededGrant) -> bool| refused.needed.iter().filter(|n| kind(n)).count();
    assert_eq!(
        kept(|n| matches!(n, NeededGrant::Run(_))),
        MAX_LISTED_REFUSALS
    );
    assert_eq!(kept(|n| matches!(n, NeededGrant::RunEnv(_))), 2);
    assert_eq!(
        kept(|n| matches!(n, NeededGrant::Env(_))),
        MAX_LISTED_REFUSALS
    );
}

/// An `outside_root` a root grants needs a handle opened there only
/// when it's the run's uncaught `FsError`, by its message; it's never
/// listed, and the record keeps a few.
#[test]
fn an_outside_root_a_root_grants_is_told_only_when_uncaught() {
    let mut refused = Refusals::default();
    refused.record_outside_granted("../a");
    refused.record_outside_granted("../a");
    assert!(refused.is_empty());
    assert_eq!(refused.outside_granted, ["outside_root: ../a"]);
    refused.need_for_uncaught("TypeError", "outside_root: ../a");
    refused.need_for_uncaught("FsError", "outside_root: ../b");
    refused.need_for_uncaught("FsError", "not_granted: ../a");
    assert_eq!(refused.needed, []);
    refused.need_for_uncaught("FsError", "outside_root: ../a");
    assert_eq!(refused.needed, [NeededGrant::Fs(FsNeed::OpenDir)]);
    for i in 0..MAX_LISTED_REFUSALS * 2 {
        refused.record_outside_granted(&format!("../{i}"));
    }
    assert_eq!(refused.outside_granted.len(), MAX_LISTED_REFUSALS);
}

/// A `net` refusal of the program's own is listed with what it needed, a child's
/// `net` first where the loopback it asked for is apart from its programs'; one a
/// server's answer brought is never listed, and needs its grant only when it's the
/// run's uncaught `NetError`, by its message, a few kept.
#[test]
fn a_net_refusal_keeps_what_it_needed_and_a_server_s_only_when_uncaught() {
    let mut refused = Refusals::default();
    let run = |need| NetNeeds {
        package: None,
        run: Some(need),
    };
    let net = |need, apart| NotGranted::Net {
        address: None,
        needs: NetNeeds {
            package: None,
            run: need,
        },
        apart,
    };
    refused.record_not_granted(net(None, false), "a.test");
    assert_eq!(refused.needed, []);
    refused.record_not_granted(net(Some(NetNeed::Host), false), "b.test");
    refused.record_not_granted(net(Some(NetNeed::Host), false), "c.test");
    assert_eq!(refused.needed, [NeededGrant::Net(NetNeed::Host)]);
    let mut refused = Refusals::default();
    refused.record_not_granted(net(Some(NetNeed::Named), true), "localhost:80");
    assert_eq!(
        refused.needed,
        [NetNeed::Child, NetNeed::Named].map(NeededGrant::Net)
    );

    let mut refused = Refusals::default();
    refused.record_net_answer("a.test:80", run(NetNeed::Redirect));
    refused.record_net_answer("a.test:80", run(NetNeed::Redirect));
    refused.record_net_answer("b.test:80", run(NetNeed::Address));
    // one no grant would have allowed takes no room
    refused.record_net_answer("d.test:80", NetNeeds::default());
    assert!(refused.is_empty());
    assert_eq!(refused.net_answers.len(), 2);
    refused.need_for_uncaught("TypeError", "not_granted: a.test:80");
    refused.need_for_uncaught("NetError", "not_granted: c.test:80");
    assert_eq!(refused.needed, []);
    refused.need_for_uncaught("NetError", "not_granted: a.test:80");
    assert_eq!(refused.needed, [NeededGrant::Net(NetNeed::Redirect)]);
    for i in 0..MAX_LISTED_REFUSALS * 2 {
        refused.record_net_answer(&format!("{i}.test"), run(NetNeed::Address));
    }
    assert_eq!(refused.net_answers.len(), MAX_LISTED_REFUSALS);
}

/// A package's `net` refusal is listed with its name, and needs what its entry
/// lacks, then what the run does; one a server's answer brought two holders
/// needs what each does, since the error says neither.
#[test]
fn a_package_s_net_refusal_keeps_what_each_side_needed() {
    let of = |name: &str, entry, run| NetNeeds {
        package: Some(PackageNetNeed {
            name: name.to_owned(),
            entry,
        }),
        run,
    };
    let package = |name: &str, need| NeededGrant::PackageNet {
        name: name.to_owned(),
        need,
    };
    let mut refused = Refusals::default();
    for (needs, target) in [
        (
            of("dep", Some(NetNeed::Host), Some(NetNeed::Named)),
            "a.test",
        ),
        (of("two", None, None), "b.test"),
    ] {
        let refusal = NotGranted::Net {
            address: None,
            needs,
            apart: false,
        };
        refused.record_not_granted(refusal, target);
    }
    assert_eq!(
        refused.needed,
        [
            package("dep", NetNeed::Host),
            NeededGrant::Net(NetNeed::Named)
        ]
    );
    let listed = |name: &str, target: &str| Refusal {
        by: RefusedBy::Net(None),
        message: format!("not_granted: {target}"),
        package: Some(name.to_owned()),
    };
    assert_eq!(
        refused.listed,
        [listed("dep", "a.test"), listed("two", "b.test")]
    );

    let mut refused = Refusals::default();
    let redirect = Some(NetNeed::Redirect);
    refused.record_net_answer("a.test:80", of("dep", redirect, redirect));
    refused.record_net_answer("a.test:80", of("two", redirect, None));
    assert!(refused.is_empty());
    refused.need_for_uncaught("NetError", "not_granted: a.test:80");
    assert_eq!(
        refused.needed,
        [
            package("dep", NetNeed::Redirect),
            NeededGrant::Net(NetNeed::Redirect),
            package("two", NetNeed::Redirect)
        ]
    );
}

/// A spawn refusal needing several variables is listed once, by its
/// program, and keeps each variable as its own need, in order, each once
/// across refusals, bounded with every other variable: past the bound the
/// rest mark that there are more, and a name over the length a need keeps
/// does too.
#[test]
fn a_spawn_refusal_needing_several_variables_keeps_each() {
    let mut refused = Refusals::default();
    let forward = |names: &[&str]| {
        NotGranted::Spawn(Some(SpawnNeed::Forward(
            names.iter().map(|name| (*name).to_owned()).collect(),
        )))
    };
    refused.record_not_granted(forward(&["CARGO_*", "RUSTUP_*", "RUSTC"]), "cargo");
    refused.record_not_granted(forward(&["RUSTC", "GIT_DIR"]), "git");
    assert_eq!(
        refused.messages(),
        ["not_granted: cargo", "not_granted: git"]
    );
    let run_env = |name: &str| NeededGrant::RunEnv(name.to_owned());
    assert_eq!(
        refused.needed,
        [
            run_env("CARGO_*"),
            run_env("RUSTUP_*"),
            run_env("RUSTC"),
            run_env("GIT_DIR")
        ]
    );
    assert!(refused.more_names.is_empty());
    let long = "L".repeat(MAX_LISTED_MESSAGE + 1);
    refused.record_not_granted(forward(&[long.as_str()]), "cargo");
    assert_eq!(refused.more_names, [NameKind::RunEnv]);
    let mut refused = Refusals::default();
    let many: Vec<String> = (0..=MAX_LISTED_REFUSALS).map(|i| format!("V{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    refused.record_not_granted(forward(&many), "cargo");
    assert_eq!(refused.needed.len(), MAX_LISTED_REFUSALS);
    assert_eq!(
        refused.needed.last(),
        Some(&run_env(&format!("V{}", MAX_LISTED_REFUSALS - 1)))
    );
    assert_eq!(refused.more_names, [NameKind::RunEnv]);
}
