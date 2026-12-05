//! Finding the real module file a resolved URL names, and the extension suggestions.

use std::path::{Path, PathBuf};

use super::error::{NodeGroFix, ResolveErrorKind};
use super::format::module_format;
use super::tree::{Entry, SourceTree};
use super::walk::{Consulted, PackageJson, Walk, lookup, package_scope};
use crate::file_id::FileId;

/// The extensions a missing-extension message suggests, in order.
const SUGGESTED_EXTENSIONS: [&str; 4] = ["ts", "js", "mjs", "mts"];

/// Checks the extension, finds the real file, checks it with `check` (its
/// containment) before anything about it is read, and checks that it loads
/// by its format, by name; a `.js` file's `"type"` is [`check_type`]'s.
/// Returns its real path and its identity. `hint` is the specifier for the
/// messages' suggestions, unset for a target whose path doesn't end in the
/// specifier's text (a package's), whose messages name the path instead.
/// `node_gro` is the Node gro a refusal's fix names.
pub(super) fn find_module(
    tree: &(impl SourceTree + ?Sized),
    path: &Path,
    hint: Option<&str>,
    node_gro: NodeGroFix,
    check: impl FnOnce(&Path) -> Result<(), ResolveErrorKind>,
) -> Result<(PathBuf, FileId), ResolveErrorKind> {
    let trailing_slash = path.as_os_str().as_encoded_bytes().ends_with(b"/");

    if path.extension().is_none() || trailing_slash {
        let mut suggestion = None;
        if let Some(hint) = hint
            && !trailing_slash
        {
            for extension in SUGGESTED_EXTENSIONS {
                if let Some(Entry::File { .. }) = lookup(tree, &path.with_extension(extension))? {
                    suggestion = Some(with_extension(hint, extension));
                    break;
                }
            }
        }
        return Err(ResolveErrorKind::NoExtension { suggestion });
    }

    let (real_path, id) = match lookup(tree, path)? {
        Some(Entry::File { path, id, .. }) => (path, id),
        Some(Entry::Dir(_) | Entry::Other) => return Err(ResolveErrorKind::NotAFile),
        None => {
            let extensions = match path.extension().and_then(|extension| extension.to_str()) {
                Some("js") => Some(("js", "ts")),
                Some("mjs") => Some(("mjs", "mts")),
                _ => None,
            };
            let ts_sibling = if let Some((extension, ts_extension)) = extensions
                && let Some(Entry::File { .. }) = lookup(tree, &path.with_extension(ts_extension))?
            {
                Some(
                    hint.and_then(|hint| replace_extension(hint, extension, ts_extension))
                        .unwrap_or_else(|| path.with_extension(ts_extension).display().to_string()),
                )
            } else {
                None
            };
            return Err(ResolveErrorKind::NotFound { ts_sibling });
        }
    };

    check(&real_path)?;
    // format by the real file's name, which a symlink can change, as the loader reads it
    module_format(&real_path, node_gro)?;
    Ok((real_path, id))
}

/// Checks that the module file at `real_path` is an ES module by its
/// package scope's `"type"` when it is a `.js` file, the nearest
/// `package.json` above it. `known` is the `package.json` that mapped a
/// target, which the walk ends at ([`package_scope`]).
pub(super) fn check_type(
    tree: &(impl SourceTree + ?Sized),
    real_path: &Path,
    known: Option<&PackageJson>,
    consulted: &mut Consulted,
) -> Result<(), ResolveErrorKind> {
    if !is_js(real_path) {
        return Ok(());
    }
    let dir = real_path.parent().unwrap_or(real_path);
    match package_scope(tree, dir, known)? {
        Walk::Found(scope) if scope.is_module_type(consulted) => Ok(()),
        Walk::Found(scope) => Err(ResolveErrorKind::NotModuleType {
            package_json: scope.into_owned().path,
        }),
        Walk::NotFound { stopped_at } => Err(ResolveErrorKind::NoTypeScope { stopped_at }),
    }
}

/// Whether the file at `path` is a `.js` file, the one format its package
/// scope's `"type"` decides.
pub fn is_js(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "js")
}

/// Splits a specifier into its path and its query-and-fragment suffix. A
/// `#` specifier's leading `#` begins its path, not a fragment.
fn split_suffix(specifier: &str) -> (&str, &str) {
    let start = usize::from(specifier.starts_with('#'));
    specifier[start..]
        .find(['?', '#'])
        .map_or((specifier, ""), |index| specifier.split_at(start + index))
}

/// The specifier with `.{extension}` appended to its path.
fn with_extension(specifier: &str, extension: &str) -> String {
    let (path, suffix) = split_suffix(specifier);
    format!("{path}.{extension}{suffix}")
}

/// The specifier with its path's extension, `from` as written, replaced by
/// `to`; none when its path doesn't end in `.{from}`, as when the extension's
/// dot is percent-encoded, so no dot of the specifier's is the one replaced.
fn replace_extension(specifier: &str, from: &str, to: &str) -> Option<String> {
    let (path, suffix) = split_suffix(specifier);
    let stem = path.strip_suffix(from)?.strip_suffix('.')?;
    Some(format!("{stem}.{to}{suffix}"))
}
