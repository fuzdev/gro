use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::path::PathBuf;

use super::*;
use crate::embed::{Embed, make_embed};
use crate::loader::prepass::loading_records;
use crate::loader::strip::strip_module_with_imports;
use crate::resolver::{
    self, Conditions, DiskTree, EmbeddedModule, MAX_MODULE_SIZE, ModuleFormat, NodeGroFix,
    PeerResolutions, ResolveOptions, Resolved, Root, Roots,
};

/// What the list's `description` says.
const PEER_LIST_DESCRIPTION: &str = "The files of Gro's peers whose code cache the binary \
    embeds: the closure of the embedded modules' imports into node_modules, each path \
    relative to it, pinned by the BLAKE3 of its bytes. A test derives it from the installed \
    peers and prints it when it differs.";

/// Peer sources of `codes`, at made-up paths.
fn sources(codes: &[&str]) -> Vec<PeerSource> {
    codes
        .iter()
        .enumerate()
        .map(|(index, code)| PeerSource {
            path: format!("p/{index}.js"),
            code: (*code).to_owned(),
        })
        .collect()
}

/// A cache standing in for each of `sources`', distinct per index.
fn caches(sources: &[PeerSource]) -> Vec<Vec<u8>> {
    (0..sources.len())
        .map(|index| vec![u8::try_from(index + 1).unwrap(); index + 3])
        .collect()
}

/// A file's cache is found only by its code, byte for byte: another of the
/// same length or of another length finds none, and nothing is found in a
/// blob of no peers.
#[test]
fn a_peer_s_cache_is_found_only_by_its_code() {
    let peers = sources(&["export const a = 1;\n", "export const b = 22;\n", "x"]);
    let made = caches(&peers);
    let blob = encode_peers(&peers, &made).unwrap();
    let cache = PeerCache::decode(&blob).unwrap();
    assert_eq!(cache.len(), 3);
    assert!(cache.is_keyed());
    for (peer, made) in peers.iter().zip(&made) {
        assert_eq!(cache.find(peer.code.as_bytes()), Some(&made[..]));
    }
    // one byte off at the same length, and one byte more or less
    assert_eq!(cache.find(b"export const a = 2;\n"), None);
    assert_eq!(cache.find(b"export const a = 1;\n\n"), None);
    assert_eq!(cache.find(b"export const a = 1;"), None);
    assert_eq!(cache.find(b"y"), None);
    assert_eq!(cache.find(b""), None);
    let empty = encode_peers(&[], &[]).unwrap();
    let empty = PeerCache::decode(&empty).unwrap();
    assert!(empty.is_empty() && empty.is_keyed());
    assert_eq!(empty.find(b"x"), None);
}

/// Two files of one length each find their own cache, the hash taken once.
#[test]
fn files_of_one_length_find_their_own_caches() {
    let peers = sources(&["aaaa", "bbbb", "cccc"]);
    let made = caches(&peers);
    let blob = encode_peers(&peers, &made).unwrap();
    let cache = PeerCache::decode(&blob).unwrap();
    assert_eq!(cache.find(b"bbbb"), Some(&made[1][..]));
    assert_eq!(cache.find(b"cccc"), Some(&made[2][..]));
    assert_eq!(cache.find(b"dddd"), None);
}

/// The blob is the module doc's: the count and the text's length, each
/// entry's hash, length, and text's length, then the caches keyed by what
/// comes before them.
#[test]
fn the_peers_blob_s_layout_is_the_module_doc_s() {
    let peers = sources(&["abc", "de"]);
    let made = caches(&peers);
    let blob = encode_peers(&peers, &made).unwrap();
    assert_eq!(blob[..8], [2, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(blob[8..8 + KEY_LEN], *blake3::hash(b"abc").as_bytes());
    assert_eq!(blob[8 + KEY_LEN..8 + ENTRY], [3, 0, 0, 0, 0, 0, 0, 0]);
    let second = 8 + ENTRY;
    assert_eq!(
        blob[second..second + KEY_LEN],
        *blake3::hash(b"de").as_bytes()
    );
    let end = 8 + 2 * ENTRY;
    let caches = CodeCache::decode(&blob[end..]).unwrap();
    assert_eq!(caches.key(), blake3::hash(&blob[..end]).as_bytes());
    assert_eq!(caches.get(1), Some(&made[1][..]));
}

/// Each file carries its import lines, read from its code when the blob is
/// made, found by its code as its cache is, and laid out after the entries,
/// padded so the caches stay aligned; a file whose code doesn't parse isn't
/// encoded.
#[test]
fn a_peer_s_import_lines_are_found_by_its_code() {
    let first = "import './a.js';\nexport * from 'x';\nawait import('y');\nimport(z);\n";
    let peers = sources(&[first, "export const b = 1;\n", "import 'q';"]);
    let made = caches(&peers);
    let blob = encode_peers(&peers, &made).unwrap();
    let cache = PeerCache::decode(&blob).unwrap();
    assert!(cache.is_keyed());
    assert_eq!(
        cache.imports(first.as_bytes()),
        Some("s./a.js\nsx\ndy\n?\n")
    );
    assert_eq!(cache.imports(b"export const b = 1;\n"), Some(""));
    assert_eq!(cache.imports(b"import 'q';"), Some("sq\n"));
    assert_eq!(cache.imports(b"import 'r';"), None);
    assert_eq!(cache.find(b"import 'q';"), Some(&made[2][..]));
    // the header's text length, each entry's, and the text, padded to 8
    let text = "s./a.js\nsx\ndy\n?\nsq\n";
    assert_eq!(blob[4..8], u32::try_from(text.len()).unwrap().to_le_bytes());
    assert_eq!(
        blob[8 + KEY_LEN + 4..8 + ENTRY],
        16_u32.to_le_bytes(),
        "the first entry's text"
    );
    let entries_end = 8 + 3 * ENTRY;
    assert_eq!(
        &blob[entries_end..entries_end + text.len()],
        text.as_bytes()
    );
    let end = (entries_end + text.len()).next_multiple_of(8);
    assert!(
        blob[entries_end + text.len()..end]
            .iter()
            .all(|byte| *byte == 0)
    );
    let decoded = CodeCache::decode(&blob[end..]).unwrap();
    assert_eq!(decoded.key(), blake3::hash(&blob[..end]).as_bytes());
    assert!(matches!(
        encode_peers(&sources(&["import ((("]), &[vec![1]]),
        Err(CodeCacheError::Malformed(_))
    ));
    // a padding byte that isn't zero, and text that isn't UTF-8
    let mut padded = blob.clone();
    padded[end - 1] = 1;
    assert!(matches!(
        PeerCache::decode(&padded),
        Err(CodeCacheError::Malformed(_))
    ));
    let mut not_utf8 = blob;
    not_utf8[entries_end] = 0xff;
    assert!(matches!(
        PeerCache::decode(&not_utf8),
        Err(CodeCacheError::Malformed(_))
    ));
    // entries whose text lengths sum to the text's, one ending inside a
    // character
    let peers = sources(&["import 'é';", "import 'q';"]);
    let blob = encode_peers(&peers, &caches(&peers)).unwrap();
    assert_eq!(
        PeerCache::decode(&blob)
            .unwrap()
            .imports("import 'é';".as_bytes()),
        Some("sé\n")
    );
    let mut split = blob;
    split[8 + KEY_LEN + 4..8 + ENTRY].copy_from_slice(&2_u32.to_le_bytes());
    split[8 + ENTRY + KEY_LEN + 4..8 + 2 * ENTRY].copy_from_slice(&5_u32.to_le_bytes());
    assert!(matches!(
        PeerCache::decode(&split),
        Err(CodeCacheError::Malformed(_))
    ));
}

/// A blob whose shape is wrong doesn't decode; one whose entries changed
/// decodes, its key no longer theirs, which only `make-embed` checks.
#[test]
fn decode_checks_the_shape_and_is_keyed_the_key() {
    let peers = sources(&["abc", "de"]);
    let blob = encode_peers(&peers, &caches(&peers)).unwrap();
    let refused =
        |blob: &[u8]| matches!(PeerCache::decode(blob), Err(CodeCacheError::Malformed(_)));
    assert!(refused(&[]));
    assert!(refused(&blob[..7]));
    assert!(refused(&blob[..8 + ENTRY]));
    let mut header = blob.clone();
    header[5] = 1;
    assert!(refused(&header));
    let mut entry = blob.clone();
    entry[8 + KEY_LEN + 5] = 1;
    assert!(refused(&entry));
    // one entry more than caches
    let mut count = blob.clone();
    count[0] = 1;
    assert!(refused(&count));
    assert!(matches!(
        encode_peers(&peers, &caches(&peers)[..1]),
        Err(CodeCacheError::Malformed(_))
    ));
    let mut hash = blob;
    hash[8] ^= 1;
    let cache = PeerCache::decode(&hash).unwrap();
    assert!(!cache.is_keyed());
}

/// The list file is tab-indented JSON, its paths sorted, as the formatter
/// keeps it, and reads back as what it pins.
#[test]
fn the_peer_list_s_json_reads_back() {
    let peers = BTreeMap::from([
        ("b/x.js".to_owned(), "22".to_owned()),
        ("a/y.js".to_owned(), "11".to_owned()),
    ]);
    let json = peer_list_json(&peers);
    assert!(json.starts_with("{\n\t\"description\": \""), "{json}");
    assert!(
        json.ends_with("\"peers\": {\n\t\t\"a/y.js\": \"11\",\n\t\t\"b/x.js\": \"22\"\n\t}\n}\n"),
        "{json}"
    );
    let list: PeerList = serde_json::from_str(&json).unwrap();
    assert_eq!(list.peers, peers);
    let empty: PeerList = serde_json::from_str(&peer_list_json(&BTreeMap::new())).unwrap();
    assert!(empty.peers.is_empty());
}

/// A checkout of `files` in a fresh directory named for `name` and the
/// process, under the system's temporary directory, returned with its
/// `src/`.
fn checkout(name: &str, files: &[(&str, &[u8])]) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("gro_peers_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, bytes) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    std::fs::create_dir_all(root.join("src")).unwrap();
    let src = root.join("src");
    (root, src)
}

/// The list pinning each of `files`' bytes.
fn pinned(files: &[(&str, &[u8])]) -> String {
    peer_list_json(
        &files
            .iter()
            .map(|(path, bytes)| ((*path).to_owned(), blake3::hash(bytes).to_hex().to_string()))
            .collect(),
    )
}

/// The build reads each pinned file, its byte order mark dropped as a load
/// drops it; without `node_modules` it fails naming `npm ci`, on bytes
/// other than a pin's, or a file missing, it fails naming the file, and
/// without the list it names no install.
#[test]
fn the_build_reads_the_pinned_files_and_only_those_bytes() {
    let a: &[u8] = b"export const a = 1;\n";
    let b: &[u8] = b"\xef\xbb\xbfexport const b = 2;\n";
    let peers = [("p/a.js", a), ("@s/q/b.js", b)];
    let list = pinned(&peers);
    let installed = |path: &str| format!("node_modules/{path}");
    let files: Vec<(String, &[u8])> = peers
        .iter()
        .map(|(path, bytes)| (installed(path), *bytes))
        .chain([("src/peer_cache.json".to_owned(), list.as_bytes())])
        .collect();
    let files: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), *b)).collect();
    let (root, src) = checkout("read", &files);
    let read = read_peer_sources(&src).unwrap();
    let read: Vec<(&str, &str)> = read
        .iter()
        .map(|peer| (peer.path.as_str(), peer.code.as_str()))
        .collect();
    assert_eq!(
        read,
        [
            ("@s/q/b.js", "export const b = 2;\n"),
            ("p/a.js", "export const a = 1;\n")
        ]
    );
    // one byte off at the same length
    std::fs::write(root.join("node_modules/p/a.js"), b"export const a = 2;\n").unwrap();
    let error = read_peer_sources(&src).unwrap_err();
    assert!(
        matches!(&error, CodeCacheError::PeerPin { path, .. } if path.ends_with("p/a.js")),
        "{error}"
    );
    assert!(error.to_string().contains("pinned_peer_list"), "{error}");
    std::fs::remove_file(root.join("node_modules/p/a.js")).unwrap();
    assert!(matches!(
        read_peer_sources(&src),
        Err(CodeCacheError::PeerRead { path, .. }) if path.ends_with("p/a.js")
    ));
    std::fs::remove_dir_all(root.join("node_modules")).unwrap();
    let error = read_peer_sources(&src).unwrap_err();
    assert!(
        matches!(&error, CodeCacheError::PeersUninstalled { dir } if dir.ends_with("node_modules")),
        "{error}"
    );
    assert!(error.to_string().contains("`npm ci`"), "{error}");
    // the list itself unread: no install fixes it, so no hint names one
    std::fs::create_dir(root.join("node_modules")).unwrap();
    std::fs::remove_file(src.join(PEER_LIST_FILE)).unwrap();
    let error = read_peer_sources(&src).unwrap_err();
    assert!(
        matches!(&error, CodeCacheError::PeerListRead { path, .. } if path.ends_with(PEER_LIST_FILE)),
        "{error}"
    );
    assert!(!error.to_string().contains("npm ci"), "{error}");
    std::fs::remove_dir_all(&root).unwrap();
}

/// The checkout's `src/peer_cache.json` is the closure of its embed's
/// imports into its `node_modules`, each file pinned to its installed
/// bytes. On a difference it prints the list derived now: after the
/// locked peers change, that's the list to pin.
///
/// It reads the checkout's `node_modules`, installed by `npm ci`, as the
/// check workflow's rust job installs it.
#[test]
fn the_pinned_peer_list_is_the_derived_closure() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = root.join("src");
    let derived = tsv_ts::run_with_stack(|| {
        let blob = make_embed(&src).unwrap();
        let embed = Embed::decode(Box::leak(blob.into_boxed_slice())).unwrap();
        peer_closure(&root, embed).unwrap()
    })
    .unwrap();
    // a missing list is one that differs, so the derived one still prints
    let pinned = std::fs::read_to_string(src.join(PEER_LIST_FILE)).unwrap_or_default();
    let derived_json = peer_list_json(&derived);
    assert!(
        pinned == derived_json,
        "src/{PEER_LIST_FILE} differs from the closure of the embed's imports into the \
         installed node_modules; with the locked dependencies installed (`npm ci`), pin this \
         list:\n{derived_json}"
    );
    // the peers the embed imports, and one only a condition reaches
    for path in [
        "@fuzdev/fuz_util/dist/args.js",
        "@fuzdev/fuz_schema/dist/schema.js",
        "esm-env/true.js",
    ] {
        assert!(derived.contains_key(path), "{path}: {derived_json}");
    }
}

/// The list file pinning `peers`, each path relative to `node_modules`
/// with the BLAKE3 of its bytes, as `peer_cache.json` holds it.
fn peer_list_json(peers: &BTreeMap<String, String>) -> String {
    let quote = |text: &str| serde_json::Value::from(text).to_string();
    let mut json = format!(
        "{{\n\t\"description\": {},\n\t\"peers\": {{",
        quote(PEER_LIST_DESCRIPTION)
    );
    for (index, (path, hash)) in peers.iter().enumerate() {
        let comma = if index + 1 < peers.len() { "," } else { "" };
        let _ = write!(json, "\n\t\t{}: {}{comma}", quote(path), quote(hash));
    }
    json.push_str(if peers.is_empty() {
        "}\n}\n"
    } else {
        "\n\t}\n}\n"
    });
    json
}

/// The JS files in the `node_modules` of the project at `project_dir` that
/// the modules of `embed` load, with the BLAKE3 of each file's bytes.
///
/// They're those loaded transitively under either condition set a run has,
/// each path relative to `node_modules`.
///
/// It follows what the loader's pre-pass follows (`loading_records`),
/// resolving each specifier with the run's own resolver from the embedded
/// module or the file that names it; a specifier that doesn't resolve, a
/// builtin, and a module of the embed lead nowhere further. A file that
/// isn't JS, or isn't UTF-8, is followed but not listed: a run hands such a
/// module no cache.
///
/// Its parses recurse on the caller's stack, which must hold tsv's
/// contract (`crate::STACK_SIZE`), as a load's does.
///
/// # Errors
///
/// Returns why `project_dir`'s real path, or a file the closure reaches,
/// couldn't be read.
fn peer_closure(
    project_dir: &Path,
    embed: Embed<'static>,
) -> Result<BTreeMap<String, String>, CodeCacheError> {
    let read_error = |path: &Path| {
        let path = path.to_owned();
        move |source| CodeCacheError::PeerRead { path, source }
    };
    let project = project_dir
        .canonicalize()
        .map_err(read_error(project_dir))?;
    let node_modules_dir = project.join(NODE_MODULES);
    let node_modules = node_modules_dir
        .canonicalize()
        .map_err(read_error(&node_modules_dir))?;
    let mut closure = BTreeMap::new();
    for development in [false, true] {
        let conditions = Conditions { development };
        let options = ResolveOptions {
            conditions,
            loaded: &|_| false,
            record: false,
            searches: None,
        };
        let mut roots = Roots::new(project.clone());
        let mut peers = PeerResolutions::default();
        let mut seen = HashSet::new();
        let mut queue = embed
            .iter()
            .enumerate()
            .map(|(index, module)| {
                let (path, code) =
                    module.map_err(|error| CodeCacheError::Embed(Box::new(error)))?;
                Ok(Importer::Embedded(EmbeddedModule {
                    index,
                    path,
                    text: code.as_bytes(),
                    imports: embed.module(path).map_or("", |module| module.imports),
                    code_cache: None,
                }))
            })
            .collect::<Result<VecDeque<Importer>, CodeCacheError>>()?;
        while let Some(importer) = queue.pop_front() {
            let (url, source, format) = match &importer {
                Importer::Embedded(module) => {
                    let Ok(url) = module.url() else { continue };
                    let code = module
                        .code()
                        .map_err(|error| CodeCacheError::Embed(Box::new(error)))?;
                    (url, Cow::Borrowed(code), ModuleFormat::JavaScript)
                }
                Importer::File { url, .. } => {
                    let Ok(path) = url.to_file_path() else {
                        continue;
                    };
                    let Ok(format) = resolver::module_format(&path, NodeGroFix::Installed) else {
                        continue;
                    };
                    if format == ModuleFormat::Json {
                        continue;
                    }
                    let bytes = std::fs::read(&path).map_err(read_error(&path))?;
                    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_MODULE_SIZE {
                        continue;
                    }
                    let pin = blake3::hash(&bytes).to_hex().to_string();
                    let Ok(code) = String::from_utf8(code_of(bytes)) else {
                        continue;
                    };
                    if format == ModuleFormat::JavaScript
                        && let Some(key) =
                            path.strip_prefix(&node_modules).ok().and_then(Path::to_str)
                    {
                        closure.insert(key.to_owned(), pin);
                    }
                    (url.clone(), Cow::Owned(code), format)
                }
            };
            let imports = if format == ModuleFormat::TypeScript {
                strip_module_with_imports(&source, &url).map(|(_, imports)| imports)
            } else {
                js_module_imports(&source, &url)
            };
            let Ok(imports) = imports else { continue };
            for (record, _) in loading_records(&imports) {
                let Some(specifier) = record.specifier_value(&source) else {
                    continue;
                };
                let resolved = match &importer {
                    Importer::Embedded(module) => resolver::resolve_from_embedded(
                        &DiskTree,
                        Ok(embed),
                        &specifier,
                        &url,
                        module.path,
                        &roots,
                        options,
                        &mut peers,
                    ),
                    Importer::File { root, .. } => resolver::resolve_from(
                        &DiskTree,
                        Ok(embed),
                        &specifier,
                        &url,
                        root,
                        &roots,
                        options,
                    ),
                };
                if let Ok(Resolved::Module(resolution)) = resolved
                    && seen.insert(resolution.url.clone())
                {
                    roots.admit(resolution.root.clone());
                    queue.push_back(Importer::File {
                        url: resolution.url,
                        root: resolution.root,
                    });
                }
            }
        }
    }
    Ok(closure)
}

/// A module the closure's walk reads the imports of.
enum Importer {
    /// A module of the embed.
    Embedded(EmbeddedModule),
    /// A file, with the root it's inside.
    File {
        /// Its URL.
        url: Url,
        /// Its root.
        root: Root,
    },
}
