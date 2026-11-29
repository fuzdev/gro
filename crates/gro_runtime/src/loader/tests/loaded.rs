//! Tests for an import of a module that loaded: it skips the walk for a
//! `.js` file's `"type"`, which a module only resolved, or whose load
//! failed, still takes.

use super::*;

/// A project with `lib/x.js` and `lib/y.js` under `lib/package.json`,
/// whose `"type"` is `"module"`.
fn fixtures(name: &str) -> DiskFixtures {
    DiskFixtures::new(
        name,
        &[
            ("main.ts", ""),
            ("lib/package.json", MODULE_TYPE),
            ("lib/x.js", SOURCE),
            ("lib/y.js", SOURCE),
        ],
    )
}

const MODULE_TYPE: &str = r#"{"type": "module"}"#;
const COMMONJS_TYPE: &str = r#"{"type": "commonjs"}"#;

/// Resolves `specifier` from the fixtures' `main.ts` as `reached` says.
fn resolve(
    loader: &Loader,
    fixtures: &DiskFixtures,
    specifier: &str,
    reached: Reached,
) -> Result<Url, String> {
    loader
        .resolve_reached(
            &DiskTree,
            specifier,
            fixtures.url("main.ts").as_str(),
            reached,
            false,
        )
        .map_err(|error| error.to_string())
}

/// Whether `result` is the refusal of a `.js` file whose scope isn't a
/// module's.
fn is_not_module_type(result: &Result<Url, String>) -> bool {
    result
        .as_ref()
        .is_err_and(|error| error.contains("which") && error.contains("does not set"))
}

/// Once a module loaded, an import of its URL, and `import.meta.resolve` of
/// it, resolve though its scope's `"type"` changed since, as Node serves a
/// loaded module, recording or not; a module that didn't load is walked
/// with the scope as it is now, refused for its `"type"`, or recording in
/// full, for the `package.json` rewritten since the run read it.
#[test]
fn an_import_of_a_loaded_module_skips_the_type_walk() {
    for recording in [Recording::Full, Recording::Off] {
        let fixtures = fixtures("loaded");
        let loader = fixtures.loader_recording("main.ts", recording);
        let url = resolve(&loader, &fixtures, "./lib/x.js", STATIC).unwrap();
        assert_eq!(load_disk(&loader, &url).unwrap(), SOURCE);
        fixtures.replace("lib/package.json", COMMONJS_TYPE);
        for reached in [
            STATIC,
            Reached::Import(Reach::Dynamic),
            Reached::MetaResolve,
        ] {
            assert_eq!(
                resolve(&loader, &fixtures, "./lib/x.js", reached),
                Ok(url.clone()),
                "{recording:?} {reached:?}"
            );
        }
        let other = resolve(&loader, &fixtures, "./lib/y.js", STATIC);
        let refused = match recording {
            Recording::Off => is_not_module_type(&other),
            Recording::Full => other
                .as_ref()
                .is_err_and(|error| error.contains("an earlier resolution in this run read")),
        };
        assert!(refused, "{recording:?}: {other:?}");
    }
}

/// A module that was resolved but whose load failed is walked again by
/// the next import, which its scope's `"type"` changed since refuses.
#[test]
fn a_module_whose_load_failed_is_walked_again() {
    let fixtures = fixtures("load_failed");
    let loader = fixtures.loader_recording("main.ts", Recording::Off);
    let url = resolve(&loader, &fixtures, "./lib/x.js", STATIC).unwrap();
    fixtures.replace("lib/x.js", SOURCE);
    let error = load_disk(&loader, &url).unwrap_err();
    assert!(error.contains("is not the one resolved"), "{error}");
    fixtures.replace("lib/package.json", COMMONJS_TYPE);
    let again = resolve(&loader, &fixtures, "./lib/x.js", STATIC);
    assert!(is_not_module_type(&again), "{again:?}");
}

/// The skip is the loaded URL's own: the same file under another query is
/// another module, walked afresh.
#[test]
fn the_skip_is_the_loaded_url_s_own() {
    let fixtures = fixtures("loaded_query");
    let loader = fixtures.loader_recording("main.ts", Recording::Off);
    let url = resolve(&loader, &fixtures, "./lib/x.js?a", STATIC).unwrap();
    assert_eq!(load_disk(&loader, &url).unwrap(), SOURCE);
    fixtures.replace("lib/package.json", COMMONJS_TYPE);
    assert_eq!(resolve(&loader, &fixtures, "./lib/x.js?a", STATIC), Ok(url));
    let bare = resolve(&loader, &fixtures, "./lib/x.js", STATIC);
    assert!(is_not_module_type(&bare), "{bare:?}");
}

/// A project with the package `dep` installed, exporting `x.js` and
/// `y.js`, both ES modules by its `"type"`.
fn package_fixtures(name: &str) -> DiskFixtures {
    DiskFixtures::new(
        name,
        &[
            ("package.json", r#"{"name": "p"}"#),
            ("main.ts", ""),
            ("node_modules/dep/package.json", DEP_MODULE),
            ("node_modules/dep/x.js", SOURCE),
            ("node_modules/dep/y.js", SOURCE),
        ],
    )
}

const DEP_MODULE: &str =
    r#"{"name": "dep", "type": "module", "exports": {"./x.js": "./x.js", "./y.js": "./y.js"}}"#;
const DEP_COMMONJS: &str =
    r#"{"name": "dep", "type": "commonjs", "exports": {"./x.js": "./x.js", "./y.js": "./y.js"}}"#;

/// A package's target that loaded skips the walk for its `"type"` too,
/// though its `package.json` is read again for its `"exports"`; one that
/// didn't load is walked.
#[test]
fn a_loaded_package_target_skips_the_type_walk() {
    let fixtures = package_fixtures("loaded_target");
    let loader = fixtures.loader_recording("main.ts", Recording::Off);
    let url = resolve(&loader, &fixtures, "dep/x.js", STATIC).unwrap();
    assert_eq!(load_disk(&loader, &url).unwrap(), SOURCE);
    fixtures.replace("node_modules/dep/package.json", DEP_COMMONJS);
    assert_eq!(resolve(&loader, &fixtures, "dep/x.js", STATIC), Ok(url));
    let other = resolve(&loader, &fixtures, "dep/y.js", STATIC);
    assert!(
        other
            .as_ref()
            .is_err_and(|error| error.contains("which is CommonJS")),
        "{other:?}"
    );
}

/// Containment runs before the skip: a relative import whose real path is
/// a loaded package's module is still refused for crossing into it.
#[test]
fn containment_runs_before_the_skip() {
    let fixtures = package_fixtures("loaded_contained");
    fixtures.link("vendor", "node_modules/dep");
    let loader = fixtures.loader_recording("main.ts", Recording::Off);
    let reaches = [STATIC, Reached::MetaResolve];
    let crossings = reaches.map(|reached| resolve(&loader, &fixtures, "./vendor/x.js", reached));
    for crossing in &crossings {
        assert!(
            crossing
                .as_ref()
                .is_err_and(|error| error.contains("which only a bare specifier reaches")),
            "{crossing:?}"
        );
    }
    let url = resolve(&loader, &fixtures, "dep/x.js", STATIC).unwrap();
    assert_eq!(load_disk(&loader, &url).unwrap(), SOURCE);
    for (reached, crossing) in reaches.into_iter().zip(crossings) {
        assert_eq!(
            resolve(&loader, &fixtures, "./vendor/x.js", reached),
            crossing,
            "{reached:?}"
        );
    }
}
