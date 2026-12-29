use std::path::Path;

use super::{Member, NativeMember, Place, ValueKind};
use crate::host::NATIVE_MEMBERS;
use crate::host::handle::HandleKind;
use crate::policy::CAPABILITIES;
use crate::resolver::{BUILTINS, Capability, UNBUILT_HOST_MODULES, find_builtin, gro_module_path};

/// The grant `module` needs: its row's, or, of one the table reserves until it's
/// built, the one of its name, which it can't be without.
fn grant_of(module: &str) -> Option<Capability> {
    if let Some(row) = find_builtin(module) {
        return row.grant;
    }
    let stem = module.strip_suffix(".ts").unwrap();
    assert!(UNBUILT_HOST_MODULES.contains(&stem), "{module} is no row");
    let name = gro_module_path(stem).unwrap();
    let named = CAPABILITIES
        .into_iter()
        .find(|capability| capability.to_string() == name);
    assert!(named.is_some(), "no grant is named for {module}");
    named
}

/// The line `tests/native_members.txt` pins `member` as: a function on
/// a kind is its method, a value on one its data.
fn pinned_line(member: &NativeMember) -> String {
    let place = match (member.place, member.member) {
        (Place::Export, _) => "export".to_owned(),
        (Place::Method(kind), Member::Function { .. }) => format!("method of {}", kind.brand),
        (Place::Method(kind), Member::Value { .. }) => format!("data of {}", kind.brand),
        (Place::Own(kind), _) => format!("own of {}", kind.brand),
    };
    let families: Vec<&str> = member.families.iter().map(|family| family.name).collect();
    let family = families.join(", ");
    let made = match member.member {
        Member::Function {
            length,
            asynchronous,
            ..
        } => format!(
            "length {length}{}",
            if asynchronous { " async" } else { "" }
        ),
        Member::Value {
            kind: ValueKind::Data,
            ..
        } => "data".to_owned(),
        Member::Value {
            kind: ValueKind::Handle(kind),
            ..
        } => format!("handle {}", kind.brand),
        Member::Value {
            kind: ValueKind::Class,
            ..
        } => format!("class {family}"),
    };
    let grant = member
        .grant
        .map_or_else(|| "grant-free".to_owned(), |grant| format!("grant {grant}"));
    let throws = match member.member {
        Member::Function { .. } if !family.is_empty() => format!(" throws {family}"),
        _ => String::new(),
    };
    format!(
        "{} {} {place} {made} {grant}{throws}",
        member.module, member.name
    )
}

/// The lines `tests/native_members.txt` pins each kind's fields as, the
/// own data its handles hold, after the members: each a datum of the
/// kind that declares it, its row's grant, but for the functions among
/// them, which are members.
fn pinned_fields() -> Vec<String> {
    let mut kinds: Vec<&'static HandleKind> = Vec::new();
    for member in NATIVE_MEMBERS {
        if let Place::Method(kind) = member.place {
            for kind in kind.lineage() {
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                }
            }
        }
    }
    let mut lines = Vec::new();
    for kind in kinds {
        let module = kind.brand.split('#').next().unwrap();
        let grant = grant_of(module)
            .map_or_else(|| "grant-free".to_owned(), |grant| format!("grant {grant}"));
        let is_member = |name| {
            NATIVE_MEMBERS
                .iter()
                .any(|member| member.place == Place::Own(kind) && member.name == name)
        };
        for field in kind.fields.iter().filter(|field| !is_member(field.name)) {
            let what = field
                .handle
                .map_or_else(|| "data".to_owned(), |of| format!("handle {}", of.brand));
            lines.push(format!(
                "{module} {} data of {} {what} {grant}",
                field.name, kind.brand
            ));
        }
    }
    lines
}

/// Every native member, pinned in `tests/native_members.txt` in the
/// table's order, as `tests/op_names.txt` pins the ops: its builtin,
/// name, place, what it is (a function's `length`, or a value's kind:
/// `data`, `handle` and the kind of handle, or `class` and the family),
/// grant, and each family a function declares it throws, then each
/// kind's fields ([`pinned_fields`]), so a member added, removed, or
/// changed fails here and gets a look; and
/// `src/test/builtin_types.test.ts` holds the file to each row's Node
/// module. To accept a change deliberately, write the list the
/// assertion prints over the file, one member a line.
#[test]
fn the_native_members_are_pinned() {
    let mut listed: String = NATIVE_MEMBERS
        .iter()
        .map(|member| pinned_line(member) + "\n")
        .chain(pinned_fields().into_iter().map(|line| line + "\n"))
        .collect();
    if listed.is_empty() {
        listed.push('\n');
    }
    assert_eq!(
        listed,
        include_str!("../../../tests/native_members.txt"),
        "the native members differ from tests/native_members.txt; update it only if the \
             change is deliberate (see this test's doc)"
    );
}

/// A member declared `bound holder` is one whose function or value is made
/// for a holder, so its body has one to act as: an export, made with each
/// namespace, or a member of a holder's record, a kind none of whose
/// members binds a receiver; never a method on a prototype every holder
/// shares, whose function carries none and could only throw.
#[test]
fn a_bound_member_is_made_for_its_holder() {
    for member in NATIVE_MEMBERS.iter().filter(|member| member.bound) {
        let made_for_one = match member.place {
            Place::Export => true,
            Place::Own(_) => false,
            Place::Method(kind) => !NATIVE_MEMBERS.iter().any(|other| {
                other.module == member.module
                    && other.place == Place::Method(kind)
                    && other.receiver
            }),
        };
        assert!(
            made_for_one,
            "{} of {} is bound on a kind whose prototype every holder shares",
            member.name, member.module
        );
    }
    assert!(
        NATIVE_MEMBERS.iter().any(|member| member.bound),
        "a bound member is among them, so the check runs"
    );
}

/// Each native member is its row's: a row of the table, or a module it
/// reserves until it's built, requiring exactly its grant, so a member of
/// a module that needs a grant can't be declared grant-free, or one of a
/// grant-free module's need one; every row's exports are its named exports, each once, so no row
/// is left without its namespace; each method goes on a kind of handle
/// of its own row's, once a kind; and a value that is a handle is of a
/// kind its row puts methods on, whose prototype the namespace is made
/// with.
#[test]
fn the_native_members_are_their_rows() {
    for member in NATIVE_MEMBERS {
        assert_eq!(
            member.grant,
            grant_of(member.module),
            "{} of {}",
            member.name,
            member.module
        );
        if let Place::Method(kind) | Place::Own(kind) = member.place {
            assert!(
                kind.brand.starts_with(&format!("{}#", member.module)),
                "{} of {}: {}",
                member.name,
                member.module,
                kind.brand
            );
        }
        if let Member::Value {
            kind: ValueKind::Handle(kind),
            ..
        } = member.member
        {
            assert!(
                NATIVE_MEMBERS.iter().any(
                    |other| other.module == member.module && other.place == Place::Method(kind)
                ),
                "{} of {}: {}",
                member.name,
                member.module,
                kind.brand
            );
        }
        let twins = NATIVE_MEMBERS.iter().filter(|other| {
            other.module == member.module
                && other.place == member.place
                && other.name == member.name
        });
        assert_eq!(twins.count(), 1, "{} of {}", member.name, member.module);
    }
    for row in BUILTINS {
        let mut exports: Vec<&str> = NATIVE_MEMBERS
            .iter()
            .filter(|member| member.module == row.specifier && member.place == Place::Export)
            .map(|member| member.name)
            .collect();
        let mut named = row.exports.to_vec();
        exports.sort_unstable();
        named.sort_unstable();
        assert_eq!(exports, named, "{}", row.specifier);
    }
    assert!(
        NATIVE_MEMBERS
            .iter()
            .any(|member| matches!(member.place, Place::Method(_))),
        "a method is among them, so the checks of one run"
    );
}

/// What makes a function, or a callback JS can reach, natively, in V8's
/// API, as source names it, however the path is spelled: every native
/// callback takes its arguments as `*CallbackArguments`, so an alias, a
/// macro, or a builder still names one where its callback is written;
/// and the form's own parts, which make a function of any callback.
const MAKERS: [&str; 17] = [
    "CallbackArguments",
    "FunctionBuilder",
    "Template",
    "::builder",
    "builder_raw",
    "new_raw",
    "Function::new",
    "Function as ",
    "set_accessor",
    "set_native_data_property",
    "set_lazy_data_property",
    "as_function_handler",
    "property_handler",
    "map_fn_to",
    "MapFnTo",
    "NativeMember {",
    "native::function",
];

/// A constructor of rustls's builders, which [`MAKERS`] would find in: V8's API
/// has nothing of the name.
const RUSTLS_BUILDER: &str = "::builder_with_provider(";

/// Each line of `source` that names a maker of [`MAKERS`].
fn makers_in(source: &str) -> Vec<&str> {
    named_in(source, &MAKERS)
        .into_iter()
        .filter(|line| {
            let line = line.replace(RUSTLS_BUILDER, "(");
            MAKERS.iter().any(|name| line.contains(name))
        })
        .collect()
}

/// What makes a promise the host settles natively, as source names it:
/// its resolver, however the path is spelled.
const RESOLVERS: [&str; 1] = ["PromiseResolver"];

/// Each line of `source`, but a comment, that names a word of `names`.
fn named_in<'a>(source: &'a str, names: &[&str]) -> Vec<&'a str> {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .filter(|line| names.iter().any(|name| line.contains(name)))
        .collect()
}

/// Whether `path`, a file under a crate's `src`, is a test's own code:
/// the file of a `tests` module (`tests.rs`, or `tests/mod.rs`) or one
/// beneath it, whose parent declares it `#[cfg(test)]`, so no build of
/// the binary compiles it. A `tests` module declared without it is the
/// binary's code, and scanned.
fn is_tests(path: &Path) -> bool {
    let parts: Vec<&std::ffi::OsStr> = path.iter().collect();
    let Some(src) = parts.iter().rposition(|part| *part == "src") else {
        return false;
    };
    let Some(at) = parts[src..]
        .iter()
        .position(|part| *part == "tests" || *part == "tests.rs")
    else {
        return false;
    };
    let parent: std::path::PathBuf = parts[..src + at].iter().collect();
    // the file declaring the parent's modules: a crate root, or the
    // module's own file beside or inside its directory
    let declaring = if at == 1 {
        vec![parent.join("lib.rs"), parent.join("main.rs")]
    } else {
        vec![parent.with_extension("rs"), parent.join("mod.rs")]
    };
    declaring.iter().any(|file| {
        std::fs::read_to_string(file)
            .is_ok_and(|source| source.contains("\n#[cfg(test)]\nmod tests;\n"))
    })
}

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// No code of the crates linked into the binary (this one, `gro_cli`,
/// `gro_v8`, `gro_sys`) makes a native function, or a native callback JS
/// can reach, but this module, from the table, the error classes
/// (`error_class.rs`), and the table of what the bootstrap is handed, which
/// no program reaches (`bootstrap/functions.rs`): a function a row's namespace or a handle held
/// that was made elsewhere would skip the form's check. Nor does any
/// make a promise's resolver but this module, whose `async` members
/// settle before they return, and `later.rs`, whose `later` members
/// settle in a later turn: a promise the host settled otherwise would
/// follow neither's rules. A test's own code, in a `tests` module's
/// file, may make either. Read from the source, as no build can tell,
/// and every spelling the reader must catch is held below.
#[test]
fn no_native_function_is_made_outside_the_form() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("src");
    let mut files = Vec::new();
    // this crate's code, and the crates linked into the binary with it
    for dir in [
        src.clone(),
        manifest.join("../gro_cli/src"),
        manifest.join("../gro_v8/src"),
        manifest.join("../gro_sys/src"),
    ] {
        rust_files(&dir, &mut files);
    }
    let allowed = [
        src.join("host/native.rs"),
        src.join("host/error_class.rs"),
        src.join("bootstrap/functions.rs"),
    ];
    let resolving = [src.join("host/native.rs"), src.join("host/later.rs")];
    let mut found = Vec::new();
    for file in files {
        if is_tests(&file) {
            continue;
        }
        let source = std::fs::read_to_string(&file).unwrap();
        let mut named = Vec::new();
        if !allowed.contains(&file) {
            named.extend(makers_in(&source));
        }
        if !resolving.contains(&file) {
            named.extend(named_in(&source, &RESOLVERS));
        }
        for line in named {
            found.push(format!("{}: {}", file.display(), line.trim()));
        }
    }
    assert_eq!(found, [""; 0]);
    // the two that settle promises make their resolvers, so the scan reads them
    for file in &resolving {
        let source = std::fs::read_to_string(file).unwrap();
        assert!(
            !named_in(&source, &RESOLVERS).is_empty(),
            "{}",
            file.display()
        );
    }
    for spelled in [
        "let resolver = v8::PromiseResolver::new(scope)?;",
        "use deno_core::v8::PromiseResolver as Made; Made::new(scope)",
        "pending: HashMap<u64, v8::Global<v8::PromiseResolver>>,",
    ] {
        assert_eq!(named_in(spelled, &RESOLVERS).len(), 1, "{spelled}");
    }
    assert_eq!(named_in("// v8::PromiseResolver::new", &RESOLVERS).len(), 0);
    // the reader finds each maker, and not one in a comment
    let made = "let f = v8::Function::builder(callback).build(scope);\n// v8::Function::new\n";
    assert_eq!(makers_in(made).len(), 1);
    for spelled in [
        "v8::FunctionBuilder::<v8::Function>::new(callback)",
        "use deno_core::v8::Function as Made; Made::builder(callback)",
        "<v8::Function>::builder(callback)",
        "v8::ObjectTemplate::new(scope).set_call_as_function_handler(callback)",
        "object.set_accessor(scope, key, getter)",
        "template.set_native_data_property(key, getter)",
        "object.set_lazy_data_property(scope, key, getter)",
        "native::function(scope, &member)",
        "fn callback(scope: &mut v8::PinScope, args: v8::FunctionCallbackArguments) {}",
    ] {
        assert_eq!(makers_in(spelled).len(), 1, "{spelled}");
    }
    let tls = "ClientConfig::builder_with_provider(provider)";
    assert_eq!(makers_in(tls).len(), 0);
    assert_eq!(makers_in(&format!("{tls}; {made}")).len(), 1);
    for maker in MAKERS {
        assert_eq!(makers_in(&format!("x::{maker}y")).len(), 1, "{maker}");
    }
}

/// `source`'s code before its tests module, failing unless the module
/// is there and ends the file, so no code of the file's own follows it
/// unread.
fn code_before_tests<'a>(source: &'a str, file: &Path) -> &'a str {
    if let Some((code, tests)) = source.split_once("\n#[cfg(test)]\nmod tests;\n") {
        assert_eq!(tests, "", "{}: code after its tests", file.display());
        return code;
    }
    let (code, tests) = source
        .split_once("\n#[cfg(test)]\nmod tests {")
        .unwrap_or_else(|| panic!("{}: no tests module", file.display()));
    let end = tests.find("\n}\n").map(|at| at + "\n}\n".len());
    assert_eq!(
        end,
        Some(tests.len()),
        "{}: code after its tests",
        file.display()
    );
    code
}

/// What a module's code can make a value of a type with out of sight
/// of a line naming the type: `Self`, a child module, a macro, an
/// included source, a derive, written plainly or under a `cfg_attr`,
/// and a numbered field, which a struct literal through an alias the
/// module didn't write names.
const BUILDERS: [&str; 9] = [
    "Self",
    "mod",
    "macro_rules",
    "include",
    "include_str",
    "include_bytes",
    "derive",
    "cfg_attr",
    "0",
];

/// Each line of `source`, but a comment, that names `type_name` or a
/// word of [`BUILDERS`], however it's used: in a call, a literal over
/// lines, a constructor passed as a function, or a macro's argument.
fn naming_in<'a>(source: &'a str, type_name: &str) -> Vec<&'a str> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .filter(|line| {
            line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|word| word == type_name || BUILDERS.contains(&word))
        })
        .collect()
}

/// No code of this crate makes a
/// [`DeclaredFamily`](crate::host::error_class::DeclaredFamily) but the
/// form, `native_members!`, from what a member declares, and its own
/// module's two makers: one made elsewhere would let a member throw a
/// family the table doesn't list for it, from a row that hands over no
/// `Error`. A test's own code, in a `tests` module's file, may make one.
/// Read from the source, by the maker's name everywhere and, in the
/// type's own module, by every line that names the type or `Self`, a
/// child module, a macro, or an included source, with its derives and
/// its test maker's `cfg` held, each of the two files counted up to
/// its tests module, which ends the file. The
/// crates linked with this one are read too, though none can name the
/// type while `host` is private to this crate. The form's own file
/// makes one on its macro's line alone, from the macro's `$family`, and
/// defines no other macro; outside it, only `host/mod.rs` reaches the
/// form, by its one invocation and its import, so no code calls the
/// arm that makes one, under the form's name or another.
#[test]
fn no_family_is_declared_outside_the_form() {
    const MAKER: &str = "of_member_declaration";
    let declared_in = |source: &str| -> usize {
        source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .filter(|line| line.contains(MAKER))
            .count()
    };
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = manifest.join("src");
    let mut files = Vec::new();
    for dir in [
        src.clone(),
        manifest.join("../gro_cli/src"),
        manifest.join("../gro_v8/src"),
        manifest.join("../gro_sys/src"),
    ] {
        rust_files(&dir, &mut files);
    }
    let form = src.join("host/native.rs");
    let own = src.join("host/error_class.rs");
    let invoking = src.join("host/mod.rs");
    let code_lines = |code: &str, holds: &dyn Fn(&str) -> bool| -> Vec<String> {
        code.lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//") && holds(line))
            .map(ToOwned::to_owned)
            .collect()
    };
    // a line that reaches the form's arms: an invocation, an import, or
    // a rename of it, or its arm that makes one
    let reaches_form = |line: &str| {
        line.contains("@declared")
            || ["!", " as", ";", ",", "}"]
                .iter()
                .any(|after| line.contains(&format!("native_members{after}")))
    };
    let mut found = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        let made = declared_in(&source);
        if file == form || file == own {
            // the macro's one call, and the maker's definition, before
            // the module's tests, which end the file
            let code = code_before_tests(&source, &file);
            assert_eq!(declared_in(code), 1, "{}", file.display());
        } else if file == invoking {
            // the one invocation, and its import, under the form's name
            assert_eq!(
                code_lines(&source, &reaches_form),
                ["use native::native_members;", "native_members! {"]
            );
        } else if (made > 0 || !code_lines(&source, &reaches_form).is_empty()) && !is_tests(&file) {
            found.push(file.display().to_string());
        }
    }
    assert_eq!(found, [""; 0]);
    // the form makes one in the macro alone, from the family a member
    // declares, which only a macro's own `$family` names, and defines
    // no other macro, which could carry the line elsewhere
    let source = std::fs::read_to_string(&form).unwrap();
    let code = code_before_tests(&source, &form);
    assert_eq!(
        code_lines(code, &|line| line.contains(MAKER)),
        ["$crate::host::error_class::DeclaredFamily::of_member_declaration(&$family);"]
    );
    assert_eq!(
        code_lines(code, &|line| line.contains("macro_rules")),
        ["macro_rules! native_members {"]
    );
    // the type's own module names it, or `Self`, in its declaration,
    // its two makers, and the four parameters that take one alone, and
    // has no child module, macro, or included source: a constructor, a
    // constant, a derive, or a trait's maker elsewhere in it, or out of
    // sight of its lines, is another maker, which no name finds
    let source = std::fs::read_to_string(&own).unwrap();
    let code = code_before_tests(&source, &own);
    assert_eq!(
        naming_in(code, "DeclaredFamily"),
        [
            "#[derive(Debug, PartialEq, Eq)]",
            "#[derive(Debug, Clone, Copy)]",
            "pub struct DeclaredFamily(&'static ErrorFamily);",
            "impl DeclaredFamily {",
            "pub const fn of_member_declaration(family: &'static ErrorFamily) -> Self {",
            "Self(family)",
            "pub const fn for_test(family: &'static ErrorFamily) -> Self {",
            "Self(family)",
            "self.0",
            "#[derive(Default)]",
            "family: DeclaredFamily,",
            "family: DeclaredFamily,",
            "family: DeclaredFamily,",
            "family: DeclaredFamily,",
            "let (kind, target, options) = (args.get(0), args.get(1), args.get(2));",
        ]
    );
    // its derives make none, and its second maker is a test's alone
    for held in [
        "\n#[derive(Debug, Clone, Copy)]\npub struct DeclaredFamily(",
        "\n    #[cfg(test)]\n    pub const fn for_test(",
    ] {
        assert!(code.contains(held), "{held}");
    }
    for spelled in [
        "pub const MADE: DeclaredFamily = DeclaredFamily(&ENV_ERROR);",
        "Self { 0: family }",
        "let built = DeclaredFamily {",
        "let [made] = [&ENV_ERROR].map(DeclaredFamily);",
        "let make = Self;",
        "macro_rules! built {",
        "mod made;",
        "include!(\"made.rs.in\");",
        "#[derive(Default)]",
        "#[cfg_attr(all(), derive(Default))]",
        "pub const MADE: Witness = Witness { 0: &ENV_ERROR };",
        "0: &ENV_ERROR,",
    ] {
        assert_eq!(naming_in(spelled, "DeclaredFamily"), [spelled], "{spelled}");
    }
    // the reader finds a call however the type is spelled, and not one in a comment
    for spelled in [
        "let errors = DeclaredFamily::of_member_declaration(&ENV_ERROR);",
        "let errors = Made::of_member_declaration(&FS_ERROR);",
        "let make = error_class::DeclaredFamily::of_member_declaration;",
    ] {
        assert_eq!(declared_in(spelled), 1, "{spelled}");
    }
    assert_eq!(declared_in("// DeclaredFamily::of_member_declaration"), 0);
}
