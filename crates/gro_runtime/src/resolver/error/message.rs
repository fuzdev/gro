//! The message each reason a specifier didn't resolve carries: the `Display`
//! of [`ResolveErrorKind`] and of [`UrlFault`].

use std::fmt;

use super::{
    GroModuleFault, MapField, NodeGroFix, PeerFault, ResolveErrorKind, TargetFault, UrlFault,
    write_specifiers,
};
use crate::resolver::builtin::{GRO_PACKAGE, Reserved, UNBUILT_HOST_MODULES};
use crate::resolver::node_builtin::{write_imports_refusal, write_refusal};
use crate::resolver::roots::Origin;
use crate::resolver::tree::ReadRefusal;
use crate::resolver::walk;
use crate::{BINARY_NAME, CHECKOUT_GRO, INSTALLED_GRO, ON_NODE_GRO};

/// What every extension message lists as loading.
const LOADING_EXTENSIONS: &str =
    ".js, .mjs, .ts, and .mts modules load, and .json modules imported with {type: 'json'}";

/// The fix for a package that can't load as an ES module, up to the Node
/// gro it ends by naming ([`NodeGroFix`]).
const PACKAGE_FIX: &str = "Fix: use a version with an ESM build, vendor an ESM bundle of it into \
                           the project, or run it";

/// The fix for an `"exports"` target whose real path leaves its package.
const TARGET_FIX: &str = "Fix: use a version of the package whose \"exports\" stay inside it";

impl fmt::Display for ResolveErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // the specifier is quoted by `ResolveError`, so these restate it only where the spec's wording does
        match self {
            Self::NodeBuiltin {
                name,
                bare,
                importer,
            } => write_refusal(f, name, *bare, importer, BINARY_NAME),
            Self::Registry => f.write_str(
                "it is a registry specifier; only files on disk load. \
                 Fix: install the package into node_modules and import it by name \
                 (a jsr: package installs from npm as @jsr/<scope>__<name>, aliased to its own name)",
            ),
            Self::Remote => f.write_str(
                "it is a remote or inline specifier; only files on disk load. \
                 Fix: save the module into the project and import it by a relative path",
            ),
            Self::UnsupportedScheme(scheme) => write!(
                f,
                "the scheme '{scheme}:' is not supported; only files on disk (file: URLs) load"
            ),
            Self::InvalidImportSpecifier => f.write_str(
                "it is not a valid # specifier: '#' alone and a specifier ending in '/' map to \
                 nothing, as in Node. Fix: import a module the package.json's \"imports\" map, \
                 like '#lib/x.ts'",
            ),
            Self::NoImportScope { dir, stopped_at } => {
                f.write_str(
                    "a # specifier resolves through the \"imports\" of the nearest package.json \
                     at or above its importer's directory, and ",
                )?;
                match stopped_at {
                    Some(stopped_at) => {
                        write!(
                            f,
                            "the search for one stopped at {}, which is world-writable, so \
                             nothing in it or above it is read. Fix: remove that directory's \
                             other-write bit (chmod o-w)",
                            stopped_at.display()
                        )?;
                        // a package.json added where the search stopped, the importer's own
                        // directory, is read only once that bit is off
                        f.write_str(if stopped_at == dir {
                            ", and when no package.json is in it or above it, add one with \
                             \"imports\" to it, or"
                        } else {
                            " when the package.json is in it or above it, or add a package.json \
                             with \"imports\" at or above the importer and below that directory, \
                             or"
                        })?;
                    }
                    // the search ends at a `node_modules` directory, as Node's does
                    None if let Some(node_modules) = dir
                        .ancestors()
                        .find(|dir| dir.file_name().is_some_and(|name| name == "node_modules")) =>
                    {
                        write!(
                            f,
                            "the search for one ended at {}, as Node's does, finding none. Fix:",
                            node_modules.display()
                        )?;
                    }
                    None => f.write_str(
                        "there is none. Fix: add a package.json with \"imports\" to that directory \
                         or one above it, or",
                    )?,
                }
                f.write_str(" import the file by a relative path")
            }
            Self::ImportNotDefined {
                package_json,
                defined: None,
            } => write!(
                f,
                "a # specifier resolves through the \"imports\" of the nearest package.json at or \
                 above its importer's directory, {}, which has none, and one in a subdirectory \
                 hides those above it, as in Node. Fix: add the mapping to its \"imports\", or \
                 import the file by a relative path",
                package_json.display()
            ),
            Self::ImportNotDefined {
                package_json,
                defined: Some(defined),
            } => {
                write!(
                    f,
                    "it is not mapped by the \"imports\" of {} ",
                    package_json.display()
                )?;
                if defined.is_empty() {
                    f.write_str("(its \"imports\" are empty)")?;
                } else {
                    write!(f, "(imports: {})", defined.join(", "))?;
                }
                f.write_str(". Fix: import a specifier it maps, or add one to its \"imports\"")
            }
            Self::ImportsPackage {
                key,
                target,
                specifier,
            } => write!(
                f,
                "the \"imports\" target {target} for '{key}' names a package or a builtin module, \
                 and a # specifier maps only to a file in the directory of its package.json. Fix: \
                 import '{specifier}' by its name"
            ),
            Self::ImportsNodeBuiltin {
                key,
                target,
                name,
                importer,
            } => write_imports_refusal(f, key, target, name, importer, BINARY_NAME),
            Self::Reserved {
                reserved: Reserved::JsSpelling(builtin),
                ..
            } => write!(
                f,
                "it is the .js spelling of the builtin module '{}', reserved so it never \
                 resolves to a package. Fix: import '{0}'",
                builtin.specifier
            ),
            Self::Reserved {
                reserved: Reserved::Respelled(builtin),
                ..
            } => write!(
                f,
                "it respells the builtin module '{}', reserved so no spelling of it resolves to \
                 a package. Fix: import '{0}'",
                builtin.specifier
            ),
            Self::Reserved {
                reserved: Reserved::Unbuilt(stem),
                node_gro,
            } => write!(
                f,
                "it names Gro's host module '{stem}.ts', which isn't on {BINARY_NAME} yet, and a \
                 host module's specifier never resolves to a package. Fix: run this {node_gro}"
            ),
            Self::Reserved {
                reserved: Reserved::Split(split),
                node_gro,
            } => {
                write!(
                    f,
                    "it names '{}.ts', which isn't one of Gro's modules: its members are modules \
                     of their own, and its specifier never resolves to a package. Fix: import \
                     what you use from ",
                    split.stem
                )?;
                write_specifiers(f, split.modules.iter().copied(), split.modules.len(), "or")?;
                // the ones refused on gro, which the fix can't promise there
                let is_unbuilt = |module: &str| {
                    module
                        .strip_suffix(".ts")
                        .is_some_and(|stem| UNBUILT_HOST_MODULES.contains(&stem))
                };
                let available = split.modules.iter().filter(|module| !is_unbuilt(module));
                let count = available.clone().count();
                if count == split.modules.len() {
                    return Ok(());
                }
                if count == 0 {
                    return write!(
                        f,
                        "; none of them is on {BINARY_NAME} yet, so run code that uses them \
                         {node_gro}"
                    );
                }
                f.write_str("; of these, only ")?;
                write_specifiers(f, available.copied(), count, "and")?;
                let verb = if count == 1 { "is" } else { "are" };
                write!(
                    f,
                    " {verb} on {BINARY_NAME} yet, so run code that uses the others {node_gro}"
                )
            }
            Self::GroModule { path, fault } => match fault {
                GroModuleFault::NodeOnly(node_gro) => write!(
                    f,
                    "it names Gro's module '{path}', which runs only on Node, so {BINARY_NAME} \
                     doesn't carry it, and a specifier of Gro's never resolves to a package. \
                     Fix: run this {node_gro}"
                ),
                GroModuleFault::Missing => write!(
                    f,
                    "Gro has no module '{path}': {BINARY_NAME} carries Gro's library, so a \
                     specifier of Gro's names one of its modules by its path in src/lib, and \
                     never resolves to a package"
                ),
                GroModuleFault::Internal => write!(
                    f,
                    "it names Gro's internal module '{path}', which Gro's package doesn't \
                     export. Fix: import what Gro exports"
                ),
                GroModuleFault::JsSpelling => {
                    let ts = path.strip_suffix(".js").unwrap_or(path);
                    write!(
                        f,
                        "it is the .js spelling of Gro's module '{ts}.ts', and a specifier of \
                         Gro's never resolves to a package. Fix: import '{GRO_PACKAGE}/{ts}.ts'"
                    )
                }
            },
            Self::GroPeer { name, fault } => match fault.as_ref() {
                PeerFault::Undeclared => write!(
                    f,
                    "Gro's library imports the package '{name}', which Gro's package.json \
                     doesn't declare as a peer dependency, so no range says which of its \
                     versions Gro works with. Fix: run this {ON_NODE_GRO}"
                ),
                PeerFault::Missing {
                    range,
                    node_modules,
                } => write!(
                    f,
                    "Gro's library imports the package '{name}', a peer dependency of Gro's at \
                     {range}, which the project doesn't install: no {}. Fix: npm i -D {name}",
                    node_modules.join(name.as_ref()).display()
                ),
                PeerFault::OutOfRange {
                    range,
                    version,
                    dir,
                } => {
                    write!(
                        f,
                        "Gro's library imports the package '{name}', a peer dependency of \
                         Gro's at {range}, and the project installs "
                    )?;
                    match version {
                        Some(version) => write!(f, "version {version}")?,
                        None => f.write_str("it with no version")?,
                    }
                    write!(
                        f,
                        " at {}. Fix: npm i -D '{name}@{range}'",
                        dir.display()
                    )
                }
                PeerFault::UnreadRange(range) => write!(
                    f,
                    "Gro's library imports the package '{name}', a peer dependency of Gro's at \
                     {range}, a range {BINARY_NAME} doesn't read, so its version can't be \
                     checked. Fix: run this {ON_NODE_GRO}"
                ),
            },
            Self::NoGroLibrary(None) => write!(
                f,
                "this run holds no copy of Gro's library, so of Gro's modules only its host \
                 modules load, and a specifier of Gro's never resolves to a package"
            ),
            Self::NoGroLibrary(Some(reason)) => write!(
                f,
                "this run's copy of Gro's library failed to load ({reason}), and a specifier \
                 of Gro's never resolves to a package"
            ),
            Self::OutsideGroLibrary => f.write_str(
                "a module of Gro's library imports only Gro's other modules, by a relative \
                 specifier that stays inside its src/lib, and packages by name",
            ),
            Self::GroImportsProject { path, project } => write!(
                f,
                "Gro's library imports it by name, and it resolves to {}, a module of the \
                 project at {}: Gro's library holds no grant and never imports the project's \
                 own modules, which hold the project's. Fix: install the package into \
                 node_modules rather than linking the project",
                path.display(),
                project.display()
            ),
            Self::Empty => f.write_str("the specifier is empty"),
            Self::InvalidUrl(fault) => write!(f, "not a valid file URL: {fault}"),
            Self::InvalidPackageName => f.write_str(
                "it is not a valid package name: a name can't start with '.' or hold '%' or '\\', \
                 and a scoped one is '@scope/name'",
            ),
            Self::NoProjectRoot {
                dir,
                stopped_at: Some(stopped_at),
            } if walk::in_node_modules(dir) =>
            {
                write!(
                    f,
                    "no project root is above {}: a module inside node_modules resolves bare \
                     specifiers within the directory holding its outermost node_modules, and the \
                     walk up to it stopped at {}, which is world-writable, so nothing in it or \
                     above it is read. Fix: remove that directory's other-write bit (chmod o-w)",
                    dir.display(),
                    stopped_at.display()
                )
            }
            Self::NoProjectRoot { dir, stopped_at } => {
                write!(
                    f,
                    "no project root is at or above {}: a bare specifier resolves only under a \
                     package.json outside node_modules that holds more than \"type\" and \
                     \"sideEffects\", and the search for one",
                    dir.display()
                )?;
                match stopped_at {
                    Some(stopped_at) => {
                        write!(
                            f,
                            " stopped at {}, which is world-writable, so nothing in it or above \
                             it is read. Fix: remove that directory's other-write bit (chmod o-w)",
                            stopped_at.display()
                        )?;
                        // a package.json added where the search stopped, the importer's own
                        // directory, is read only once that bit is off
                        f.write_str(if stopped_at == dir {
                            ", and when the project has no package.json in it or above it, add \
                             one to it with the package installed in its node_modules"
                        } else {
                            " when the project's package.json is in it or above it, or add a \
                             package.json at or above the importer and below that directory, \
                             with the package installed in the node_modules beside the \
                             package.json"
                        })
                    }
                    None => f.write_str(
                        " reached the filesystem's root. Fix: add a package.json at the project \
                         root, with the package installed in the node_modules beside it",
                    ),
                }
            }
            Self::PackageNotFound { name, bound } => {
                match &bound.package_json {
                    Some(package_json) => write!(
                        f,
                        "no package '{name}' is installed: no node_modules/{name} directory from \
                         the importer up to {}, which ends the search, as every package.json \
                         outside node_modules does except one holding nothing but \"type\" and \
                         \"sideEffects\"",
                        package_json.display()
                    )?,
                    None => write!(
                        f,
                        "no package '{name}' is installed: no node_modules/{name} directory from \
                         the importer up to {}, which holds the node_modules the importer is in \
                         and ends the search",
                        bound.dir.display()
                    )?,
                }
                if let Some(above) = &bound.above {
                    write!(
                        f,
                        ", and the node_modules beside {} is not searched (npm and yarn \
                         workspaces, which install at their root, aren't supported yet)",
                        above.display()
                    )?;
                }
                write!(
                    f,
                    ". Fix: install it into {}",
                    bound.dir.join("node_modules").display()
                )
            }
            Self::WorldWritablePackage { name, dir } => write!(
                f,
                "package '{name}' is found through {}, which is world-writable, so nothing in it \
                 is read: any user can plant or replace a package there. Fix: remove the \
                 directory's other-write bit (chmod o-w), then reinstall the package",
                dir.display()
            ),
            Self::NoPackageJson(dir) => write!(
                f,
                "{} has no package.json, so it is not an installed package. \
                 Fix: reinstall the package",
                dir.display()
            ),
            Self::InvalidPackageJson { path, reason } => {
                write!(
                    f,
                    "{} is not a valid package.json: {reason}. Fix: correct it",
                    path.display()
                )?;
                // only an installed package's can be reinstalled
                if walk::in_node_modules(path) {
                    f.write_str(", or reinstall the package")?;
                }
                Ok(())
            }
            Self::NoExports {
                package_json,
                node_gro,
            } => write!(
                f,
                "{} declares no \"exports\" (the field is absent, or null, a boolean, or a \
                 number, which Node reads as absent), and only \"exports\" is read (not \"main\" \
                 or \"module\"). {PACKAGE_FIX} {node_gro}",
                package_json.display()
            ),
            Self::NotExported {
                subpath,
                package_json,
                exported,
            } => {
                write!(
                    f,
                    "subpath '{subpath}' is not exported by {} ",
                    package_json.display()
                )?;
                if exported.is_empty() {
                    f.write_str("(it exports no subpath under this run's conditions)")?;
                } else {
                    write!(
                        f,
                        "(exports under this run's conditions: {})",
                        exported.join(", ")
                    )?;
                }
                f.write_str(
                    ". Fix: import an exported subpath, or add one to the package's \"exports\"",
                )
            }
            Self::NoMatchingCondition {
                field,
                subpath,
                unmatched,
                conditions,
            } => {
                match field {
                    MapField::Exports => write!(f, "no condition matches for subpath '{subpath}'")?,
                    MapField::Imports => {
                        write!(f, "no condition matches for '{subpath}' in \"imports\"")?;
                    }
                }
                write!(
                    f,
                    ": the package's conditions [{}] don't, and only {} are matched. Fix: add a \
                     \"gro\" or \"import\" condition before the others",
                    unmatched.join(", "),
                    conditions.names().join(", ")
                )
            }
            Self::InvalidTarget {
                field,
                key,
                target,
                reason,
            } => {
                write!(f, "the \"{field}\" target {target} for '{key}' is invalid: ")?;
                f.write_str(match (reason, field) {
                    (TargetFault::NotRelative | TargetFault::Bare | TargetFault::NamesNothing, _) => {
                        "a target must start with './'"
                    }
                    (TargetFault::Segment, _) => {
                        "a target can't have a '.', '..', or 'node_modules' segment, \
                         percent-encoded or not"
                    }
                    (TargetFault::EmptySegment, _) => {
                        "a target can't have an empty segment ('//' or a trailing '/')"
                    }
                    (TargetFault::Outside, MapField::Exports) => "it leaves the package's directory",
                    (TargetFault::Outside, MapField::Imports) => {
                        "it leaves the directory of its package.json"
                    }
                    (TargetFault::NotATarget, _) => {
                        "a target is a string, an array, an object of conditions, or null"
                    }
                })?;
                match field {
                    MapField::Exports => f.write_str(
                        ". Fix: use a version of the package whose \"exports\" are valid",
                    ),
                    MapField::Imports => f.write_str(
                        ". Fix: correct the target, or for an installed package, use a version \
                         whose \"imports\" are valid",
                    ),
                }
            }
            Self::InvalidSubpath {
                field: MapField::Exports,
                key,
                matched,
            } => write!(
                f,
                "the part of the subpath the pattern '{key}' matches, '{matched}', has a '.', \
                 '..', or 'node_modules' segment, percent-encoded or not, makes an empty \
                 segment in the target, or takes the target out of the package's directory, and \
                 a pattern never substitutes those. Fix: import the module by its plain subpath"
            ),
            Self::InvalidSubpath {
                field: MapField::Imports,
                key,
                matched,
            } => write!(
                f,
                "the part of it the \"imports\" pattern '{key}' matches, '{matched}', has a '.', \
                 '..', or 'node_modules' segment or spells one with the target around it, \
                 percent-encoded or not, makes an empty segment in the target, or takes the target \
                 out of the directory of its package.json, and a pattern never substitutes those. \
                 Fix: import the module by its plain path"
            ),
            Self::Target {
                path,
                error,
                node_gro,
            } => {
                let path = path.display();
                match &**error {
                    Self::NotFound { ts_sibling } => {
                        write!(f, "the package exports it as {path}, which does not exist")?;
                        if let Some(ts_sibling) = ts_sibling {
                            write!(f, " ('{ts_sibling}' does)")?;
                        }
                        f.write_str(". Fix: reinstall the package")
                    }
                    Self::NotModuleType { .. } | Self::NoTypeScope { stopped_at: None } => write!(
                        f,
                        "the package exports it as {path}, which is CommonJS (no \"type\": \
                         \"module\", not .mjs), and only ES modules load. {PACKAGE_FIX} \
                         {node_gro}"
                    ),
                    Self::OutsideRoot {
                        path: real, root, ..
                    } => write!(
                        f,
                        "the package exports it as {path}, which resolves to {}, outside {}, and \
                         an \"exports\" target stays inside its package. {TARGET_FIX}",
                        real.display(),
                        root.display()
                    ),
                    Self::IntoNodeModules { path: real, root } => write!(
                        f,
                        "the package exports it as {path}, which resolves to {}, inside \
                         node_modules below {}, and an \"exports\" target stays inside its \
                         package. {TARGET_FIX}",
                        real.display(),
                        root.display()
                    ),
                    Self::IntoPackageRoot { path: real, root } => write!(
                        f,
                        "the package exports it as {path}, which resolves to {}, inside {root}, \
                         and an \"exports\" target stays inside its package. {TARGET_FIX}",
                        real.display()
                    ),
                    error => write!(f, "the package exports it as {path}: {error}"),
                }
            }
            Self::ImportTarget {
                package_json,
                path,
                error,
            } => {
                let mapped = format!(
                    "the \"imports\" of {} map it to {}",
                    package_json.display(),
                    path.display()
                );
                match &**error {
                    Self::OutsideRoot {
                        path: real,
                        root,
                        package,
                    } => {
                        write!(
                            f,
                            "{mapped}, which resolves to {}, outside {}, and a # specifier's \
                             target stays inside the directory of the package.json that maps it \
                             and inside its importer's root. ",
                            real.display(),
                            root.display()
                        )?;
                        match package {
                            Some(_) => f.write_str(
                                "Fix: use a version of the package whose \"imports\" stay inside \
                                 it",
                            ),
                            None => write!(
                                f,
                                "Fix: map it to a file inside {}, or import the file by name if \
                                 it is a package's",
                                root.display()
                            ),
                        }
                    }
                    Self::IntoNodeModules { path: real, root } => write!(
                        f,
                        "{mapped}, which resolves to {}, inside node_modules below {}, which only \
                         a bare specifier reaches, through the package's \"exports\". Fix: \
                         import it by name",
                        real.display(),
                        root.display()
                    ),
                    Self::IntoPackageRoot { path: real, root } => {
                        write!(f, "{mapped}, which resolves to {}, inside {root}", real.display())?;
                        match &root.origin {
                            Origin::Package { name, .. } => write!(
                                f,
                                ", which only a bare specifier reaches, through its \"exports\". \
                                 Fix: import it by name ('{name}' or a subpath it exports)"
                            ),
                            Origin::Project | Origin::Embedded => {
                                f.write_str(", which a package's modules never reach")
                            }
                        }
                    }
                    error => write!(f, "{mapped}: {error}"),
                }
            }
            Self::NoExtension { suggestion } => {
                f.write_str(
                    "the path has no extension; extensions and directory indexes are never probed",
                )?;
                if let Some(suggestion) = suggestion {
                    write!(f, ". Did you mean '{suggestion}'?")?;
                }
                Ok(())
            }
            Self::NotFound { ts_sibling } => {
                f.write_str("no such file")?;
                if let Some(ts_sibling) = ts_sibling {
                    write!(f, ", but '{ts_sibling}' exists; write the real extension")?;
                }
                Ok(())
            }
            Self::NotAFile => f.write_str(
                "it is not a regular file (a directory or a special file); name a module file",
            ),
            Self::CommonJs => f.write_str(
                "a .cts file is CommonJS, and only ES modules load. \
                 Fix: rename it to .ts or .mts and use import and export",
            ),
            Self::NotModuleType { package_json } => write!(
                f,
                "a .js file is an ES module only under \"type\": \"module\", which {} does not \
                 set, and CommonJS is not supported. Fix: add \"type\": \"module\" to it, or \
                 rename the file to .mjs",
                package_json.display()
            ),
            Self::NoTypeScope { stopped_at: None } => f.write_str(
                "a .js file is an ES module only under a package.json with \"type\": \"module\", \
                 and none is above it (the format is never guessed from the code). \
                 Fix: rename the file to .mjs, or add a package.json with \"type\": \"module\"",
            ),
            Self::NoTypeScope {
                stopped_at: Some(stopped_at),
            } => write!(
                f,
                "a .js file is an ES module only under a package.json with \"type\": \"module\", \
                 and the search for one stopped at {}, which is world-writable, so nothing in it \
                 or above it is read (the format is never guessed from the code). Fix: rename the \
                 file to .mjs, or move it under a package.json with \"type\": \"module\" in a \
                 directory that isn't world-writable",
                stopped_at.display()
            ),
            Self::Jsx => write!(
                f,
                "JSX is not supported, so .tsx does not load; {LOADING_EXTENSIONS}"
            ),
            Self::Declaration => f.write_str(
                "a declaration file holds only types, with no code to run. \
                 Fix: import the module it declares, or use 'import type' for its types",
            ),
            Self::SvelteModule(node_gro) => {
                f.write_str(
                    "a Svelte module (.svelte.ts, .svelte.js, or a name like .svelte.test.ts) \
                     needs the Svelte compiler, which is not supported yet. Fix: run it ",
                )?;
                let command = match node_gro {
                    NodeGroFix::Installed => INSTALLED_GRO,
                    NodeGroFix::Checkout => CHECKOUT_GRO,
                    // a listed task's fix is an edit to the policy file, with
                    // no command to give an example of
                    NodeGroFix::Unlist(_) => return write!(f, "{node_gro}"),
                };
                // an example inside the fix's parentheses
                let fix = node_gro.to_string();
                write!(
                    f,
                    "{}, like {command} test for a .svelte.test.ts)",
                    fix.strip_suffix(')').unwrap_or(&fix)
                )
            }
            Self::UnsupportedExtension(extension) => write!(
                f,
                "the extension '.{extension}' does not load as a module; {LOADING_EXTENSIONS}"
            ),
            Self::OutsideRoot {
                path,
                root,
                package: None,
            } => write!(
                f,
                "it resolves to {}, outside {}, and a relative or absolute specifier resolves \
                 only inside its importer's root, the project's directory or a package's own. \
                 Fix: move the module inside {1}, or install it as a package and import it by name",
                path.display(),
                root.display()
            ),
            Self::OutsideRoot {
                path,
                root,
                package: Some(name),
            } => write!(
                f,
                "it resolves to {}, outside package '{name}' at {}, and a package's relative and \
                 absolute specifiers resolve only inside it, so the package reaches outside \
                 itself. Fix: use a version of the package that doesn't",
                path.display(),
                root.display()
            ),
            Self::PackageImportsProject {
                package,
                path,
                project,
            } => write!(
                f,
                "package '{package}' imports it by name, and it resolves to {}, a module of the \
                 project at {}: a package can't import the project's own modules by name, since \
                 through one it would reach the grants the project's modules hold",
                path.display(),
                project.display()
            ),
            Self::InNoPackage(path) => write!(
                f,
                "it resolves to {}, inside node_modules but in no package, so it has no origin. \
                 Fix: run a file inside a package (node_modules/<name>/...)",
                path.display()
            ),
            Self::IntoNodeModules { path, root } => write!(
                f,
                "it resolves to {}, inside node_modules below {}, which only a bare specifier \
                 reaches, through the package's \"exports\". Fix: import it by name",
                path.display(),
                root.display()
            ),
            Self::IntoPackageRoot { path, root } => {
                write!(f, "it resolves to {}, inside {root}", path.display())?;
                match &root.origin {
                    Origin::Package { name, .. } => write!(
                        f,
                        ", which only a bare specifier reaches, through its \"exports\". Fix: \
                         import it by name ('{name}' or a subpath it exports)"
                    ),
                    Origin::Project | Origin::Embedded => {
                        f.write_str(", which a package's modules never reach")
                    }
                }
            }
            Self::RootConflict {
                path,
                recorded,
                admitted,
            } => {
                write!(
                    f,
                    "{} was resolved inside {recorded}, and {admitted} was then admitted around \
                     it, so its origin would depend on the import order",
                    path.display()
                )?;
                // the project's root is admitted first, so only a package's is admitted around one
                let Origin::Package { name, .. } = &admitted.origin else {
                    return Ok(());
                };
                match &recorded.origin {
                    Origin::Project | Origin::Embedded => write!(
                        f,
                        ". Fix: import it by name ('{name}' or a subpath it exports) everywhere, \
                         not by a relative path"
                    ),
                    Origin::Package { name: holder, .. } => write!(
                        f,
                        ". Two packages hold it, '{name}' inside '{holder}'. Fix: import it \
                         through only one of them, or install '{name}' on its own rather than \
                         inside '{holder}'"
                    ),
                }
            }
            Self::SymlinkLoop(path) => write!(
                f,
                "{} leads into a symlink loop, so it names no file or directory. \
                 Fix: remove the looping link, or point it at what it should name (for a \
                 package, reinstall it)",
                path.display()
            ),
            Self::Io { path, message, .. } => {
                write!(f, "failed to read {}: {message}", path.display())
            }
            Self::ReadReplacedSinceFirstRead(path) => write!(
                f,
                "cannot read {}: {}",
                path.display(),
                ReadRefusal::ReplacedSinceFirstRead
            ),
            Self::ReadReplacedSinceLookup(path) => write!(
                f,
                "cannot read {}: {}",
                path.display(),
                ReadRefusal::ReplacedSinceLookup
            ),
            Self::ReadOutsideBox(path, fix) => write!(
                f,
                "cannot read {}: it lies outside the box's roots{fix}",
                path.display(),
            ),
            Self::ReadOutsideGraph(path) => write!(
                f,
                "cannot read {}: the entry is in no project, so the run reads only the \
                 package.json files its import graph's resolution read before it started, and \
                 this isn't one. Fix: add --allow-read= naming its directory",
                path.display(),
            ),
        }
    }
}

impl fmt::Display for UrlFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Join(error) => write!(f, "{error}"),
            Self::NoLocalPath => f.write_str("names no local path"),
            Self::ImporterNoLocalPath => f.write_str("the importer names no local path"),
            Self::EncodedSeparator(path) => write!(
                f,
                "the path {path} has an encoded '/' or '\\' (%2F or %5C), which never names a \
                 separator"
            ),
            Self::EncodedNul(path) => write!(f, "the path {path} has an encoded NUL (%00)"),
            Self::NotAbsolute => f.write_str("not an absolute path"),
        }
    }
}
