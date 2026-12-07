//! Resolving one specifier into the graph, and the failure each records.

use deno_core::ModuleSpecifier;
use url::Url;

use super::grant::{GrantRefusal, PackageRefusal, check_grant};
use super::graph::{FailureReason, Graph, LoadFailure, Reached};
use super::{RefusalMessage, Refused};
use crate::Authority;
use crate::bootstrap::Instances;
use crate::host::native::Holder;
use crate::resolver::{
    Builtin, EmbeddedModule, Origin, ResolveError, ResolveErrorKind, Resolved, SourceTree, UrlFault,
};
use crate::stack::shown_url;

/// What an import of a builtin is checked against and resolved to: the
/// run's authority, none for eval's, and the instances it declared.
#[derive(Clone, Copy)]
pub(super) struct Granting<'a> {
    /// The run's authority.
    pub authority: Option<&'a Authority>,
    /// The instances it declared ([`Instances::of`]).
    pub instances: Instances,
}

/// Resolves `specifier`, imported by the module at `referrer`, into `graph`,
/// as [`Loader::resolve_reached`](super::Loader::resolve_reached) describes,
/// an import of a builtin checked against `granting`, and refused with
/// import attributes when `attributed`.
pub(super) fn resolve_into<M: RefusalMessage>(
    graph: &mut Graph,
    granting: Granting<'_>,
    tree: &impl SourceTree,
    specifier: &str,
    referrer: &str,
    reached: Reached,
    attributed: bool,
) -> Result<ModuleSpecifier, Refused<M>> {
    let importer = graph.importer_url(referrer).map_err(|error| {
        Refused::of(FailureReason::UnknownImporter, || {
            format!("cannot resolve '{specifier}': the importer '{referrer}' is not a URL: {error}")
        })
    })?;
    let refused = |error: ResolveError| {
        let message = M::build(|| error.to_string());
        Refused {
            reason: Box::new(FailureReason::Resolve(error.kind)),
            message,
        }
    };
    // every importer was resolved here first, the entry by `Loader::new`
    let Some(resolved) = graph.resolve(tree, specifier, &importer) else {
        return Err(Refused::of(FailureReason::UnknownImporter, || {
            format!(
                "cannot resolve '{specifier}': the importer '{referrer}' was never resolved",
                referrer = shown_url(referrer)
            )
        }));
    };
    let mut resolution = match resolved.map_err(refused)? {
        Resolved::Module(resolution) => resolution,
        // before its grant is checked, recording nothing of it
        Resolved::Builtin(builtin) if attributed => {
            return Err(Refused::of(
                FailureReason::Load(LoadFailure::BuiltinAttributes(builtin)),
                || {
                    format!(
                        "cannot import '{specifier}' from {}: a builtin module takes no import \
                         attributes",
                        shown_url(referrer)
                    )
                },
            ));
        }
        Resolved::Builtin(builtin) => {
            return resolve_builtin(
                graph, granting, tree, builtin, specifier, &importer, reached,
            );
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
/// for an import, once its grant is checked against `granting`'s authority
/// and the importer's origin ([`check_grant`], which reads `tree` for a
/// refusal), recorded with the edge to it, the URL of the instance the run
/// declared for the importer's package where there's one; for
/// `import.meta.resolve`, the row's, unchecked, since it imports nothing.
fn resolve_builtin<M: RefusalMessage>(
    graph: &mut Graph,
    granting: Granting<'_>,
    tree: &impl SourceTree,
    builtin: &'static Builtin,
    specifier: &str,
    importer: &Url,
    reached: Reached,
) -> Result<ModuleSpecifier, Refused<M>> {
    // the table's URLs parse, which its tests check
    let url = Url::parse(builtin.url).map_err(|error| {
        Refused::of(
            FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::Join(error))),
            || {
                format!(
                    "cannot resolve '{specifier}': its URL {} is invalid: {error}",
                    builtin.url
                )
            },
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
    let not_granted = |refusal: GrantRefusal| {
        let message = M::build(|| {
            format!(
                "cannot import '{specifier}' from {}: {}",
                shown_url(importer.as_str()),
                refusal.reason(graph, builtin)
            )
        });
        Refused {
            reason: Box::new(FailureReason::NotGranted { builtin, refusal }),
            message,
        }
    };
    if let Err(refusal) = check_grant(graph, granting.authority, tree, builtin, importer, origin) {
        return Err(not_granted(refusal));
    }
    let url = match instance_url(graph, granting, builtin, importer, origin) {
        Ok(Some(instance)) => instance,
        Ok(None) => url,
        Err(refusal) => return Err(not_granted(refusal)),
    };
    graph.admit_builtin(&url, builtin);
    graph.link(importer, specifier, reach, &url);
    Ok(url)
}

/// The URL of the instance of `builtin` the run declared for the package
/// whose module at `importer`, of `origin`, imports it, `None` where the
/// importer isn't a package whose entry gives it one. An entry that accepts
/// a row a package imports as an instance of its own, with no instance
/// declared for it, is refused rather than given the row's namespace, which
/// acts as the project: [`Instances::of`] and the grant check read the one
/// authority, so it can happen only if they come to disagree.
fn instance_url(
    graph: &Graph,
    granting: Granting<'_>,
    builtin: &Builtin,
    importer: &Url,
    origin: &Origin,
) -> Result<Option<ModuleSpecifier>, GrantRefusal> {
    let (Some(Authority::Confined { packages, .. }), Origin::Package { .. }) =
        (granting.authority, origin)
    else {
        return Ok(None);
    };
    let Some((index, package)) = graph.root(importer).and_then(|root| {
        packages
            .iter()
            .enumerate()
            .find(|(_, package)| package.is_at(&root.dir))
    }) else {
        return Ok(None);
    };
    if !builtin
        .grant
        .is_some_and(|grant| package.accepted.has_instance(grant))
    {
        return Ok(None);
    }
    Holder::package(index)
        .and_then(|holder| granting.instances.url(builtin.specifier, holder))
        // the table's URLs parse, and an instance's is one with a query
        .and_then(|url| Url::parse(url).ok())
        .map(Some)
        .ok_or_else(|| GrantRefusal::Package {
            name: package.name.clone(),
            missing: PackageRefusal::NoInstance,
        })
}

/// The URL of the embedded `module`, which `specifier` named, imported by
/// `importer`: for an import, recorded with the edge to it; for
/// `import.meta.resolve`, as it is, since it imports nothing.
fn resolve_embedded<M: RefusalMessage>(
    graph: &mut Graph,
    module: EmbeddedModule,
    specifier: &str,
    importer: &Url,
    reached: Reached,
) -> Result<ModuleSpecifier, Refused<M>> {
    // the copy's paths parse, which its tests check
    let url = graph.embedded_url(&module).map_err(|error| {
        Refused::of(
            FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::Join(error))),
            || {
                format!(
                    "cannot resolve '{specifier}': Gro's module {} has no valid URL: {error}",
                    module.path
                )
            },
        )
    })?;
    let Reached::Import(reach) = reached else {
        return Ok(url);
    };
    graph.admit_embedded(&url, module);
    graph.link(importer, specifier, reach, &url);
    Ok(url)
}
