use super::*;
use crate::resolver::{BUILTINS, UNBUILT_HOST_MODULES};

fn modules(pairs: &[(&str, &str)]) -> EmbedContents {
    EmbedContents {
        modules: pairs
            .iter()
            .map(|(path, code)| ((*path).to_owned(), (*code).to_owned()))
            .collect(),
        ..EmbedContents::default()
    }
}

/// A run's copy is loaded once, the first time it's asked for, and a
/// load that failed is that failure every time after; a run handed none
/// holds none.
#[test]
fn a_run_s_copy_loads_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static LOADS: AtomicUsize = AtomicUsize::new(0);
    static FAILS: AtomicUsize = AtomicUsize::new(0);
    static BLOB: [u8; 16] = [0; 16];
    let embed = RunEmbed::new(Some(|| {
        LOADS.fetch_add(1, Ordering::SeqCst);
        Embed::decode(&BLOB)
    }));
    assert_eq!(LOADS.load(Ordering::SeqCst), 0);
    for _ in 0..3 {
        assert!(embed.get().is_ok_and(|embed| embed.is_empty()));
    }
    assert_eq!(LOADS.load(Ordering::SeqCst), 1);
    let failing = RunEmbed::new(Some(|| {
        FAILS.fetch_add(1, Ordering::SeqCst);
        Err(EmbedError::Malformed("broken"))
    }));
    for _ in 0..3 {
        assert_eq!(
            failing.get().err(),
            Some(Some("the embed is malformed: broken"))
        );
    }
    assert_eq!(FAILS.load(Ordering::SeqCst), 1);
    assert_eq!(RunEmbed::default().get().err(), Some(None));
}

/// A blob decodes to the modules it was made of, each found by its
/// path, and to none it wasn't.
#[test]
fn a_blob_decodes_to_its_modules() {
    let pairs = [
        ("a.ts", "export const a = 1;\n"),
        ("b.ts", ""),
        ("internal/c.ts", "// \u{2013} a dash\nexport {};\n"),
        ("internal/d.ts", "x"),
    ];
    let blob = encode(&modules(&pairs)).unwrap();
    let embed = Embed::decode(&blob).unwrap();
    assert_eq!(embed.len(), pairs.len());
    assert_eq!(embed.iter().collect::<Result<Vec<_>, _>>().unwrap(), pairs);
    for (path, code) in pairs {
        assert_eq!(embed.get(path).unwrap(), Some(code));
        assert!(embed.contains(path));
    }
    for absent in ["", "a", "a.tsx", "c.ts", "internal/", "z.ts"] {
        assert_eq!(embed.get(absent).unwrap(), None, "{absent}");
        assert!(!embed.contains(absent));
    }
    let empty = encode(&EmbedContents::default()).unwrap();
    assert_eq!(empty, [0; 16]);
    let embed = Embed::decode(&empty).unwrap();
    assert!(embed.is_empty());
    assert_eq!(embed.get("a.ts").unwrap(), None);
    assert!(!embed.is_left_out("a.ts"));
    assert_eq!(embed.peer_range("a"), None);
}

/// The modules left out and the peers decode beside the modules, each
/// found by its path or name, and nothing else is found as one.
#[test]
fn a_blob_decodes_to_its_left_out_modules_and_peers() {
    let contents = EmbedContents {
        left_out: vec!["b.ts".to_owned(), "internal/z.ts".to_owned()],
        peers: vec![
            ("@fuzdev/fuz_util".to_owned(), ">=0.83.0".to_owned()),
            ("typescript".to_owned(), "^6".to_owned()),
        ],
        ..modules(&[("a.ts", "a"), ("c.ts", "c")])
    };
    let blob = encode(&contents).unwrap();
    let embed = Embed::decode(&blob).unwrap();
    assert_eq!(embed.len(), 2);
    assert_eq!(embed.get("a.ts").unwrap(), Some("a"));
    assert_eq!(embed.get("b.ts").unwrap(), None);
    assert!(embed.is_left_out("b.ts"));
    assert!(embed.is_left_out("internal/z.ts"));
    for path in ["a.ts", "c.ts", "z.ts", "", "typescript"] {
        assert!(!embed.is_left_out(path), "{path}");
    }
    assert_eq!(
        embed.left_out().collect::<Vec<_>>(),
        ["b.ts", "internal/z.ts"]
    );
    assert_eq!(embed.peer_range("@fuzdev/fuz_util"), Some(">=0.83.0"));
    assert_eq!(embed.peer_range("typescript"), Some("^6"));
    for name in ["@fuzdev/fuz_schema", "a.ts", ">=0.83.0", ""] {
        assert_eq!(embed.peer_range(name), None, "{name}");
    }
    assert_eq!(
        embed.peers().collect::<Vec<_>>(),
        [("@fuzdev/fuz_util", ">=0.83.0"), ("typescript", "^6")]
    );
}

/// The layout the module doc gives: the counts, the offsets, the text,
/// each module's imports after its code.
#[test]
fn a_blob_is_the_counts_the_offsets_and_the_text() {
    let contents = EmbedContents {
        left_out: vec!["c.ts".to_owned()],
        peers: vec![("p".to_owned(), "^1".to_owned())],
        ..modules(&[("a.ts", "xy"), ("b.ts", "import 'q';")])
    };
    let blob = encode(&contents).unwrap();
    let mut expected = Vec::new();
    for count in [2_u32, 1, 1] {
        expected.extend_from_slice(&count.to_le_bytes());
    }
    for offset in [0_u32, 4, 6, 6, 10, 21, 24, 28, 29, 31] {
        expected.extend_from_slice(&offset.to_le_bytes());
    }
    expected.extend_from_slice(b"a.tsxyb.tsimport 'q';sq\nc.tsp^1");
    assert_eq!(blob, expected);
}

/// Each module carries its imports, read from its code when the blob is
/// made by the records a run loads: a static import or re-export, an
/// `import()` of a string literal, and a mark for one of a computed name,
/// never an `import type`; a module whose code doesn't parse, or whose
/// specifier holds a line break, isn't encoded.
#[test]
fn a_module_carries_its_imports() {
    let code = "import a from './a.ts';\n\
                import type {T} from 'types';\n\
                import {type U} from 'typed';\n\
                export * from '@fuzdev/fuz_util/x.ts';\n\
                const b = await import('./b.ts');\n\
                const c = await import(name);\n";
    let blob = encode(&modules(&[("m.ts", code), ("n.ts", "export {};")])).unwrap();
    let embed = Embed::decode(&blob).unwrap();
    let imports = embed.module("m.ts").unwrap().imports;
    assert_eq!(
        imports,
        "s./a.ts\nstyped\ns@fuzdev/fuz_util/x.ts\nd./b.ts\n?\n"
    );
    assert_eq!(
        crate::loader::prepass::read_import_lines(imports),
        (
            vec![
                ("./a.ts".to_owned(), crate::loader::graph::Reach::Static),
                ("typed".to_owned(), crate::loader::graph::Reach::Static),
                (
                    "@fuzdev/fuz_util/x.ts".to_owned(),
                    crate::loader::graph::Reach::Static
                ),
                ("./b.ts".to_owned(), crate::loader::graph::Reach::Dynamic),
            ],
            true
        )
    );
    assert_eq!(embed.module("n.ts").unwrap().imports, "");
    assert_eq!(
        crate::loader::prepass::read_import_lines(""),
        (Vec::new(), false)
    );
    for code in ["import (((", "import 'a\\nb';"] {
        assert!(
            matches!(
                encode(&modules(&[("m.ts", code)])),
                Err(EmbedError::Malformed(_))
            ),
            "{code}"
        );
    }
}

#[test]
fn encode_refuses_lists_out_of_order() {
    for pairs in [[("b.ts", ""), ("a.ts", "")], [("a.ts", ""), ("a.ts", "")]] {
        assert!(matches!(
            encode(&modules(&pairs)),
            Err(EmbedError::Malformed(_))
        ));
    }
    let owned = |paths: &[&str]| paths.iter().map(|path| (*path).to_owned()).collect();
    for left_out in [&["b.ts", "a.ts"][..], &["a.ts", "a.ts"], &["m.ts"]] {
        let contents = EmbedContents {
            left_out: owned(left_out),
            ..modules(&[("m.ts", "")])
        };
        assert!(
            matches!(encode(&contents), Err(EmbedError::Malformed(_))),
            "{left_out:?}"
        );
    }
    for names in [["b", "a"], ["a", "a"]] {
        let contents = EmbedContents {
            peers: names
                .iter()
                .map(|name| ((*name).to_owned(), "^1".to_owned()))
                .collect(),
            ..EmbedContents::default()
        };
        assert!(
            matches!(encode(&contents), Err(EmbedError::Malformed(_))),
            "{names:?}"
        );
    }
}

/// Every kind of malformed blob is refused before anything is read
/// from it, never read past or panicked on.
#[test]
fn decode_refuses_a_malformed_blob() {
    let good = encode(&modules(&[("a.ts", "xy"), ("b.ts", "z")])).unwrap();
    // the first offset, after the three counts
    let first = COUNTS * WORD;
    let with = |at: usize, value: u32| {
        let mut blob = good.clone();
        blob[at..at + 4].copy_from_slice(&value.to_le_bytes());
        blob
    };
    // a path's text, which the decode reads, unlike a module's code
    let mut not_utf8 = good.clone();
    let path_start = good.len() - "a.tsxyb.tsz".len();
    not_utf8[path_start] = 0xff;
    // a module's imports, which the decode reads too
    let mut imports_not_utf8 = encode(&modules(&[("a.ts", "import 'q';")])).unwrap();
    let last = imports_not_utf8.len() - 2;
    imports_not_utf8[last] = 0xff;
    let mut split = encode(&modules(&[("a.ts", "\u{e9}")])).unwrap();
    // the path's end moved inside the code's two-byte character
    split[first + 4..first + 8].copy_from_slice(&5_u32.to_le_bytes());
    let blob = |counts: [u32; 3], offsets: &[u32], text: &[u8]| {
        [
            counts
                .iter()
                .flat_map(|count| count.to_le_bytes())
                .collect(),
            offsets
                .iter()
                .flat_map(|offset| offset.to_le_bytes())
                .collect(),
            text.to_vec(),
        ]
        .concat()
    };
    let cases: [(&str, Vec<u8>); 20] = [
        ("empty", vec![]),
        ("short counts", vec![1, 0, 0, 0, 0, 0, 0, 0]),
        ("text before the first path", with(first, 1)),
        ("text in an empty blob", blob([0, 0, 0], &[1], b"a")),
        ("count past the offsets", with(0, 3)),
        ("count past usize", with(0, u32::MAX)),
        ("left-out count past usize", with(4, u32::MAX)),
        ("peer count past usize", with(8, u32::MAX)),
        ("an offset past the text", with(first + 4 * 6, 12)),
        (
            "a left-out path not UTF-8",
            blob([0, 1, 0], &[0, 1], b"\xff"),
        ),
        (
            "a peer's range not UTF-8",
            blob([0, 0, 1], &[0, 1, 2], b"p\xff"),
        ),
        ("offsets out of order", with(first + 4 * 2, 3)),
        ("last offset short", with(first + 4 * 6, 10)),
        ("text not UTF-8", not_utf8),
        ("a module's imports not UTF-8", imports_not_utf8),
        ("an offset inside a character", split),
        (
            "paths out of order",
            blob([2, 0, 0], &[0, 4, 6, 6, 10, 11, 11], b"b.tsxya.tsz"),
        ),
        (
            "left-out paths out of order",
            blob([0, 2, 0], &[0, 4, 8], b"b.tsa.ts"),
        ),
        (
            "peers out of order",
            blob([0, 0, 2], &[0, 1, 3, 4, 6], b"b^1a^1"),
        ),
        (
            "a path embedded and left out",
            blob([1, 1, 0], &[0, 4, 5, 5, 9], b"a.tsxa.ts"),
        ),
    ];
    for (name, blob) in cases {
        assert!(
            matches!(Embed::decode(&blob), Err(EmbedError::Malformed(_))),
            "{name}"
        );
    }
    assert!(Embed::decode(&good).is_ok());
    assert!(Embed::decode(&blob([1, 1, 1], &[0, 4, 5, 5, 9, 10, 12], b"a.tsxb.tsp^1")).is_ok());
}

/// A module's code is checked as UTF-8 when it's read as text, not when
/// the blob decodes: a blob whose one module's code isn't decodes, finds
/// the module, its bytes as they are, and refuses its code as text, while
/// another module's code reads as it is.
#[test]
fn a_module_s_code_is_checked_when_read() {
    let good = encode(&modules(&[("a.ts", "xy"), ("b.ts", "\u{e9}")])).unwrap();
    // the text: `a.ts`, `xy`, `b.ts`, then the two bytes of `\u{e9}`
    let text = good.len() - 12;
    for (code, refused, read) in [(text + 4, "a.ts", "b.ts"), (text + 10, "b.ts", "a.ts")] {
        let mut blob = good.clone();
        blob[code] = 0xff;
        let embed = Embed::decode(&blob).unwrap();
        assert!(embed.contains(refused));
        let malformed = |error: Option<EmbedError>| {
            matches!(
                error,
                Some(EmbedError::Malformed("a module's code isn't UTF-8"))
            )
        };
        assert!(malformed(embed.get(refused).err()));
        let bytes = embed.module(refused).unwrap().code;
        assert_eq!(bytes.first(), Some(&0xff));
        assert!(malformed(code_text(bytes).err()));
        assert!(embed.iter().any(|module| malformed(module.err())));
        assert!(embed.get(read).unwrap().is_some(), "{read}");
        let bytes = embed.module(read).unwrap().code;
        assert!(code_text(bytes).is_ok(), "{read}");
    }
    // a span inside a character: the path's end moved into `\u{e9}`
    let mut split = encode(&modules(&[("a.ts", "\u{e9}")])).unwrap();
    split[COUNTS * WORD + 4..COUNTS * WORD + 8].copy_from_slice(&5_u32.to_le_bytes());
    assert!(matches!(
        Embed::decode(&split),
        Err(EmbedError::Malformed(_))
    ));
}

/// The runtime's host modules, as the check reads them: a row's and an
/// unbuilt one's file each.
#[test]
fn host_module_paths_are_the_rows_and_the_unbuilt() {
    let paths = host_module_paths();
    assert_eq!(paths.len(), BUILTINS.len() + UNBUILT_HOST_MODULES.len());
    for path in [
        "fs.ts",
        "fs_error.ts",
        "tsv.ts",
        "net.ts",
        "watch.ts",
        "stdin.ts",
    ] {
        assert!(paths.contains(path), "{path}");
    }
    assert!(
        paths
            .iter()
            .all(|path| is_lib_module_path(path) && !path.contains('@')),
        "{paths:?}"
    );
}

/// A sort read from JSON, `embedded` and `host_modules` given and every
/// other group empty.
fn sort(embedded: &[&str], host_modules: &[&str]) -> SortJson {
    sort_left_out(embedded, host_modules, &[])
}

/// A sort as [`sort`] reads, with `node_only` listing `left_out`.
fn sort_left_out(embedded: &[&str], host_modules: &[&str], left_out: &[&str]) -> SortJson {
    let group = |modules: &[&str]| serde_json::json!({"reason": "r", "modules": modules});
    serde_json::from_value(serde_json::json!({
        "description": "d",
        "embedded": embedded,
        "excluded": {
            "host_modules": group(host_modules),
            "node_roots": group(&[]),
            "node_loader": group(&[]),
            "node_only": group(left_out),
            "node_builtin_task_bodies": group(&[]),
            "genfiles": group(&[]),
            "reaches_node": group(&[]),
        }
    }))
    .unwrap()
}

#[test]
fn check_sort_accepts_the_runtime_s_host_modules() {
    let paths = host_module_paths();
    let host_modules: Vec<&str> = paths.iter().map(String::as_str).collect();
    let file = Path::new("embed.json");
    check_sort(file, &sort(&["a.ts", "internal/b.ts"], &host_modules)).unwrap();
    check_sort(file, &sort(&[], &host_modules)).unwrap();
}

/// Each refusal of the module doc, each by its kind.
#[test]
fn check_sort_refuses_what_the_build_cant_embed() {
    let paths = host_module_paths();
    let host_modules: Vec<&str> = paths.iter().map(String::as_str).collect();
    let file = Path::new("embed.json");
    let refused = |embedded: &[&str], host_modules: &[&str]| {
        check_sort(file, &sort(embedded, host_modules)).unwrap_err()
    };
    for embedded in [&["b.ts", "a.ts"][..], &["a.ts", "a.ts"]] {
        assert!(matches!(
            refused(embedded, &host_modules),
            EmbedError::Unsorted {
                list: "embedded",
                ..
            }
        ));
    }
    let mut reversed = host_modules.clone();
    reversed.reverse();
    assert!(matches!(
        refused(&[], &reversed),
        EmbedError::Unsorted {
            list: "host_modules",
            ..
        }
    ));
    for path in [
        "a.js",
        "/a.ts",
        "../a.ts",
        "./a.ts",
        "a/../b.ts",
        "a//b.ts",
        "a\\b.ts",
        "",
    ] {
        assert!(
            matches!(refused(&[path], &host_modules), EmbedError::Path { .. }),
            "{path}"
        );
    }
    let without_fs: Vec<&str> = host_modules
        .iter()
        .copied()
        .filter(|path| *path != "fs.ts")
        .collect();
    let EmbedError::HostModules { missing, extra, .. } = refused(&[], &without_fs) else {
        panic!("not a host-module refusal");
    };
    assert_eq!((missing, extra), (vec!["fs.ts".to_owned()], vec![]));
    let mut with_extra = host_modules.clone();
    with_extra.push("zz.ts");
    let EmbedError::HostModules { missing, extra, .. } = refused(&[], &with_extra) else {
        panic!("not a host-module refusal");
    };
    assert_eq!((missing, extra), (vec![], vec!["zz.ts".to_owned()]));
    assert!(matches!(
        refused(&["fs.ts"], &host_modules),
        EmbedError::EmbedsHostModule { .. }
    ));
    let refused_left_out = |embedded: &[&str], left_out: &[&str]| {
        check_sort(file, &sort_left_out(embedded, &host_modules, left_out)).unwrap_err()
    };
    assert!(matches!(
        refused_left_out(&["a.ts"], &["a.ts"]),
        EmbedError::ListedTwice { .. }
    ));
    assert!(matches!(
        refused_left_out(&[], &["a.js"]),
        EmbedError::Path { .. }
    ));
    check_sort(file, &sort_left_out(&["a.ts"], &host_modules, &["b.ts"])).unwrap();
}

/// The peers read, in their names' order, and each refusal of them.
#[test]
fn peers_are_read_in_order_and_refused_unread() {
    let file = Path::new("package.json");
    let peers = parse_peers(
            file,
            r#"{"name": "x", "peerDependencies": {"z": "^1", "@a/b": ">=0.83.0", "m": "^5.0.3 || ^6.0.0"}}"#,
        )
        .unwrap();
    assert_eq!(
        peers,
        [
            ("@a/b".to_owned(), ">=0.83.0".to_owned()),
            ("m".to_owned(), "^5.0.3 || ^6.0.0".to_owned()),
            ("z".to_owned(), "^1".to_owned()),
        ]
    );
    assert_eq!(parse_peers(file, r#"{"name": "x"}"#).unwrap(), []);
    for text in [
        "not json",
        r#"{"peerDependencies": []}"#,
        r#"{"peerDependencies": {"a": 1}}"#,
    ] {
        assert!(
            matches!(parse_peers(file, text), Err(EmbedError::Peers { .. })),
            "{text}"
        );
    }
    let Err(EmbedError::PeerRange { name, range, .. }) =
        parse_peers(file, r#"{"peerDependencies": {"a": "^1", "b": "~1.2.3"}}"#)
    else {
        panic!("an unread range was accepted");
    };
    assert_eq!((name.as_str(), range.as_str()), ("b", "~1.2.3"));
}

/// The JSON's shape is checked whole: a group missing, or a field it
/// doesn't know, is refused.
#[test]
fn the_sort_s_shape_is_checked() {
    let parse = |value: serde_json::Value| serde_json::from_value::<SortJson>(value).is_err();
    let group = serde_json::json!({"reason": "r", "modules": []});
    let groups = serde_json::json!({
        "host_modules": group, "node_roots": group, "node_loader": group,
        "node_only": group, "node_builtin_task_bodies": group, "genfiles": group,
        "reaches_node": group,
    });
    let whole = serde_json::json!({"description": "d", "embedded": [], "excluded": groups});
    assert!(!parse(whole.clone()));
    let mut extra = whole.clone();
    extra["other"] = serde_json::json!([]);
    assert!(parse(extra));
    let mut missing = whole.clone();
    missing["excluded"]
        .as_object_mut()
        .unwrap()
        .remove("genfiles");
    assert!(parse(missing));
    let mut extra_group = whole;
    extra_group["excluded"]["other"] = group;
    assert!(parse(extra_group));
}

/// The checkout's own: `src/embed.json` makes a blob, each module's
/// code its source in `src/lib` stripped in place.
#[test]
fn the_checkout_s_embed_is_its_stripped_modules() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src");
    let blob = tsv_ts::run_with_stack(|| make_embed(&src).unwrap()).unwrap();
    let embed = Embed::decode(&blob).unwrap();
    let Sorted { embedded, left_out } = read_sort(&src.join(SORT_FILE)).unwrap();
    assert!(!embedded.is_empty());
    assert_eq!(
        embed
            .iter()
            .map(|module| module.unwrap().0)
            .collect::<Vec<_>>(),
        embedded
    );
    assert!(!left_out.is_empty());
    assert_eq!(embed.left_out().collect::<Vec<_>>(), left_out);
    for path in [
        "invoke.ts",
        "loader.ts",
        "library_load.ts",
        "internal/build_task_run.ts",
    ] {
        assert!(embed.is_left_out(path), "{path}");
    }
    // a builtin with no grants is embedded, its body left out
    assert!(!embed.is_left_out("build.task.ts"));
    // the package's own peers, each read
    assert_eq!(
        embed
            .peers()
            .map(|(name, range)| (name.to_owned(), range.to_owned()))
            .collect::<Vec<_>>(),
        read_peers(&src.join("../package.json")).unwrap()
    );
    for name in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "typescript"] {
        assert!(embed.peer_range(name).is_some(), "{name}");
    }
    // blanked in place: each line keeps its count of UTF-16 units
    let lines = |text: &str| -> Vec<usize> {
        text.split('\n')
            .map(|line| line.encode_utf16().count())
            .collect()
    };
    let mut stripped = 0;
    for (path, code) in embed.iter().map(Result::unwrap) {
        let source = std::fs::read_to_string(src.join(LIB_DIR).join(path)).unwrap();
        assert_eq!(lines(code), lines(&source), "{path}");
        stripped += usize::from(code != source);
    }
    assert!(stripped > 0);
}
