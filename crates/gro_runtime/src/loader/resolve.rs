//! Resolving one specifier into the graph, the builtins' grant check, and
//! the failure each records.

use deno_core::ModuleSpecifier;
use url::Url;

use super::Refused;
use super::graph::{FailureReason, Graph, LoadFailure, Reached};
use crate::resolver::{
    Builtin, EmbeddedModule, Origin, ResolveError, ResolveErrorKind, Resolved, SourceTree, UrlFault,
};
use crate::stack::shown_url;
use crate::{Authority, ON_NODE_GRO};

/// Resolves `specifier`, imported by the module at `referrer`, into `graph`,
/// as [`Loader::resolve_reached`](super::Loader::resolve_reached) describes,
/// an import of a builtin checked against `authority`, and refused with
/// import attributes when `attributed`.
pub(super) fn resolve_into(
    graph: &mut Graph,
    authority: Option<&Authority>,
    tree: &impl SourceTree,
    specifier: &str,
    referrer: &str,
    reached: Reached,
    attributed: bool,
) -> Result<ModuleSpecifier, Refused> {
    let importer = Url::parse(referrer).map_err(|error| {
        Refused::new(
            FailureReason::UnknownImporter,
            format!(
                "cannot resolve '{specifier}': the importer '{referrer}' is not a URL: {error}"
            ),
        )
    })?;
    let refused = |error: ResolveError| {
        let message = error.to_string();
        Refused::new(FailureReason::Resolve(error.kind), message)
    };
    // every importer was resolved here first, the entry by `Loader::new`
    let Some(resolved) = graph.resolve(tree, specifier, &importer) else {
        return Err(Refused::new(
            FailureReason::UnknownImporter,
            format!(
                "cannot resolve '{specifier}': the importer '{referrer}' was never resolved",
                referrer = shown_url(referrer)
            ),
        ));
    };
    let mut resolution = match resolved.map_err(refused)? {
        Resolved::Module(resolution) => resolution,
        // before its grant is checked, recording nothing of it
        Resolved::Builtin(builtin) if attributed => {
            return Err(Refused::new(
                FailureReason::Load(LoadFailure::BuiltinAttributes(builtin)),
                format!(
                    "cannot import '{specifier}' from {}: a builtin module takes no import \
                     attributes",
                    shown_url(referrer)
                ),
            ));
        }
        Resolved::Builtin(builtin) => {
            return resolve_builtin(graph, authority, builtin, specifier, &importer, reached);
        }
        Resolved::Embedded(module) => {
            return resolve_embedded(graph, module, specifier, &importer, reached);
        }
    };
    // read whether or not the root is admitted
    graph.consult(std::mem::take(&mut resolution.files_consulted));
    let Reached::Import(reach) = reached else {
        return Ok(resolution.url);
    };
    graph.admit(&resolution).map_err(|kind| {
        refused(ResolveError {
            specifier: specifier.to_owned(),
            importer: shown_url(referrer),
            kind,
        })
    })?;
    graph.link(&importer, specifier, reach, &resolution.url);
    Ok(resolution.url)
}

/// The URL of `builtin`, which `specifier` named, imported by `importer`:
/// for an import, once its grant is checked against `authority` and the
/// importer's origin, recorded with the edge to it; for
/// `import.meta.resolve`, unchecked, since it imports nothing.
fn resolve_builtin(
    graph: &mut Graph,
    authority: Option<&Authority>,
    builtin: &'static Builtin,
    specifier: &str,
    importer: &Url,
    reached: Reached,
) -> Result<ModuleSpecifier, Refused> {
    // the table's URLs parse, which its tests check
    let url = Url::parse(builtin.url).map_err(|error| {
        Refused::new(
            FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::Join(error))),
            format!(
                "cannot resolve '{specifier}': its URL {} is invalid: {error}",
                builtin.url
            ),
        )
    })?;
    let Reached::Import(reach) = reached else {
        return Ok(url);
    };
    #[expect(
        clippy::expect_used,
        reason = "`resolve_into`'s `Graph::resolve` resolved from the importer, nothing is \
                  recorded since, and both it and `Graph::origin` answer for exactly a module's, \
                  a generated entry's, and an embedded module's record"
    )]
    let origin = graph
        .origin(importer)
        .expect("the importer `Graph::resolve` resolved from has an origin");
    if let Err(reason) = check_grant(graph, authority, builtin, origin) {
        return Err(Refused::new(
            FailureReason::NotGranted {
                builtin,
                origin: origin.clone(),
            },
            format!(
                "cannot import '{specifier}' from {}: {reason}",
                shown_url(importer.as_str())
            ),
        ));
    }
    graph.admit_builtin(&url, builtin);
    graph.link(importer, specifier, reach, &url);
    Ok(url)
}

/// The URL of the embedded `module`, which `specifier` named, imported by
/// `importer`: for an import, recorded with the edge to it; for
/// `import.meta.resolve`, as it is, since it imports nothing.
fn resolve_embedded(
    graph: &mut Graph,
    module: EmbeddedModule,
    specifier: &str,
    importer: &Url,
    reached: Reached,
) -> Result<ModuleSpecifier, Refused> {
    // the copy's paths parse, which its tests check
    let url = module.url().map_err(|error| {
        Refused::new(
            FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::Join(error))),
            format!(
                "cannot resolve '{specifier}': Gro's module {} has no valid URL: {error}",
                module.path
            ),
        )
    })?;
    let Reached::Import(reach) = reached else {
        return Ok(url);
    };
    graph.admit_embedded(&url, module);
    graph.link(importer, specifier, reach, &url);
    Ok(url)
}

/// Whether an importer of `origin` may import `builtin` under `authority`,
/// or why not. With no authority (eval's) nothing is imported, a grant-free
/// builtin included, which is checked before the grant. Gro's embedded
/// library imports only a grant-free one, under every authority. A
/// package's refusal under a command of Gro's, whose entry is generated,
/// names the Node gro, which runs the package's import, unconfined, but for
/// Gro's own checkout, whose Node gro doesn't run it.
fn check_grant(
    graph: &Graph,
    authority: Option<&Authority>,
    builtin: &Builtin,
    origin: &Origin,
) -> Result<(), String> {
    let Some(authority) = authority else {
        return Err(builtin.grant.map_or_else(
            || "eval imports no builtin module".to_owned(),
            |capability| {
                format!("it needs the grant '{capability}', and eval imports no builtin module")
            },
        ));
    };
    let Some(capability) = builtin.grant else {
        return Ok(());
    };
    // the message is made only for a refusal, never for a granted import
    match (authority, origin) {
        (_, Origin::Embedded) => Err(format!(
            "it needs the grant '{capability}', and Gro's library holds no grant, whatever the \
             run grants: its code is handed what it uses"
        )),
        (Authority::Confined(_), Origin::Package { name, .. }) => {
            // Gro's own checkout installs no Gro for the package to import
            let fix = if graph.is_generated() && !graph.roots().gro_checkout() {
                format!(". Fix: run this {ON_NODE_GRO}")
            } else {
                String::new()
            };
            Err(format!(
                "it needs the grant '{capability}', which package '{name}' isn't granted: only \
                 the project's own modules are granted host modules{fix}"
            ))
        }
        (Authority::Confined(grants), Origin::Project) if !grants.holds(capability) => Err(
            format!("it needs the grant '{capability}', which this run doesn't grant"),
        ),
        (Authority::Confined(_), Origin::Project) | (Authority::Unconfined, _) => Ok(()),
    }
}
