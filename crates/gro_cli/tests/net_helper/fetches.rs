//! A program's `net.fetch` in a run's box, by the helper beside it. No program
//! can import the module yet, so the run is given its handle as a global, by the
//! variable its process is started with (`gro_runtime::net_testing`).

use std::path::Path;
use std::process::Command;

use gro_runtime::code_cache::scripts::ScriptCaches;
use gro_runtime::confine::Confinement;
use gro_runtime::confine::run::{RunClosed, RunConfined, probe_floor};
use gro_runtime::engine::{EngineOptions, init_engine, init_run_engine};
use gro_runtime::net_helper::{ReadyHelper, TEST_NET_ENV};
use gro_runtime::net_testing::cases;
use gro_runtime::net_testing::site::Site;
use gro_runtime::net_testing::tls_server::{AUTHORITY, Serving};
use gro_runtime::snapshot::{SNAPSHOT_FILE, StartupSnapshot, WebScripts};
use gro_runtime::{
    Authority, Grants, NetGrant, PastBox, RunPins, RuntimeOptions, STACK_SIZE, resolve_file_entry,
    run_file, run_main,
};
use serde_json::Value;

use super::{
    Spoken, TRUSTS_OURS, again, confine_as_is, confined, has_namespaces, project, ready, say, shown,
};
use crate::support::{KillOnDrop, Scratch, wait_bounded};

/// The snapshot's residual scripts, beside it.
const RESIDUAL_FILE: &str = "residual.json";

/// `deno_web`'s scripts, for a start from no snapshot.
fn web_scripts() -> WebScripts {
    WebScripts::in_dir(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vendor/deno_web"
    ))
}

/// Writes into `dir` the snapshot the runs start from, since a start from none
/// reads scripts the box has nothing of.
pub fn make_snapshot(dir: &Path) {
    let dir = dir.to_owned();
    on_engine_stack(move || {
        let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
        let snapshot = gro_runtime::snapshot::make_snapshot(engine, web_scripts()).unwrap();
        let residual: Vec<(&str, &str)> = snapshot
            .residual_lazy_js
            .iter()
            .map(|script| (&*script.specifier, &*script.code))
            .collect();
        std::fs::write(dir.join(SNAPSHOT_FILE), &snapshot.bytes).unwrap();
        let residual = serde_json::to_string(&residual).unwrap();
        std::fs::write(dir.join(RESIDUAL_FILE), residual).unwrap();
    });
}

fn read_snapshot(dir: &Path) -> StartupSnapshot {
    let residual = std::fs::read(dir.join(RESIDUAL_FILE)).unwrap();
    let residual: Vec<(String, String)> = serde_json::from_slice(&residual).unwrap();
    let residual: Vec<(&'static str, &'static str)> = residual
        .into_iter()
        .map(|(specifier, code)| (&*specifier.leak(), &*code.leak()))
        .collect();
    StartupSnapshot {
        bytes: std::fs::read(dir.join(SNAPSHOT_FILE)).unwrap().leak(),
        residual_lazy_js: residual.leak(),
        script_caches: ScriptCaches::NONE,
    }
}

fn on_engine_stack(run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

/// The authority of a run granted `hosts` and nothing else.
fn granted(hosts: &str) -> Authority {
    Authority::confined(Grants {
        net: Some(NetGrant::of(hosts.split(',')).unwrap()),
        ..Grants::default()
    })
}

/// Runs `project`'s `main.mjs` in no box, granted `hosts`, then says how it ended.
pub fn run_unboxed(project: &str, hosts: &str) {
    let authority = granted(hosts);
    let project = std::fs::canonicalize(project).unwrap();
    on_engine_stack(move || {
        let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
        let options = RuntimeOptions {
            authority,
            web_scripts: Some(web_scripts()),
            ..RuntimeOptions::default()
        };
        let outcome = run_main(engine, &options, Path::new("main.mjs"), &project);
        outcome.result.unwrap();
        say("ok");
        if let Some(runtime) = outcome.runtime {
            runtime.forget();
        }
    });
}

/// Runs `project`'s `main.mjs` in a run's box, granted `hosts`, its console this
/// process's output, then says how it ended and each refusal listed.
pub fn run(snapshot: &Path, project: &str, hosts: &str) {
    let snapshot = read_snapshot(snapshot);
    let mut confined = confined("namespace", project, hosts).unwrap();
    let helper = ready(&mut confined);
    run_confined(snapshot, confined, Some(helper), project, hosts);
}

/// [`run`], granted a host and started with no helper, as gro starts no run.
pub fn run_unhelped(snapshot: &Path, project: &str) {
    let snapshot = read_snapshot(snapshot);
    let closed = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
    let confined = confine_as_is(closed, "namespace", project).unwrap();
    run_confined(snapshot, confined, None, project, "localhost");
}

fn run_confined(
    snapshot: StartupSnapshot,
    confined: RunConfined,
    helper: Option<ReadyHelper>,
    project: &str,
    hosts: &str,
) {
    let authority = granted(hosts);
    let project = std::fs::canonicalize(project).unwrap();
    on_engine_stack(move || {
        let engine = init_run_engine(confined, &EngineOptions::default()).unwrap();
        let options = RuntimeOptions {
            snapshot: Some(snapshot),
            authority,
            ..RuntimeOptions::default()
        };
        let entry = resolve_file_entry(Path::new("main.mjs"), &project).unwrap();
        let pins = RunPins::pin(&options.authority, None, entry.root());
        let entry = entry.prepare(&options.authority, options.conditions);
        let past = PastBox {
            helper,
            ..PastBox::default()
        };
        let outcome = run_file(engine, &options, entry, pins, past, &project);
        say(&match &outcome.result {
            Ok(()) => "ok".to_owned(),
            Err(error) => format!("{error}").replace('\n', " "),
        });
        let listed: Vec<&str> = outcome
            .refused
            .listed
            .iter()
            .map(|refusal| &*refusal.message)
            .collect();
        say(&listed.join(", "));
        if let Some(runtime) = outcome.runtime {
            runtime.forget();
        }
    });
}

/// A directory with the snapshot in it.
pub fn snapshot(name: &str) -> Scratch {
    let dir = Scratch::new(name, &[]);
    std::fs::create_dir_all(&dir.0).unwrap();
    let mut made = KillOnDrop(again(&["snapshot", shown(&dir)]).spawn().unwrap());
    assert!(wait_bounded("the snapshot", &mut made).success());
    dir
}

/// A project whose `main.mjs` is `program`.
pub fn with_program(name: &str, program: &str) -> Scratch {
    let project = project(name);
    // named, or the root is looked for above, where the box reads nothing
    std::fs::write(project.0.join("package.json"), r#"{"name": "p"}"#).unwrap();
    std::fs::write(project.0.join("main.mjs"), program).unwrap();
    project
}

/// Every case both runtimes run gives in the box what it gives in none.
pub fn case() {
    let snapshot = snapshot("fetches_snapshot");
    for is_tls in [false, true] {
        for (case, expected) in cases::expected() {
            each(&snapshot, &case, &expected, is_tls);
        }
    }
}

fn each(snapshot: &Scratch, case: &str, expected: &Value, is_tls: bool) {
    let sites = cases::Sites::start(is_tls).unwrap();
    let program = format!(
        "const cases = {};
const got = await cases.{case}({{ net, {} }});
console.log(JSON.stringify(got));",
        cases::SOURCE.trim_end().trim_end_matches(';'),
        sites.members()
    );
    let project = with_program(&format!("fetches_{case}"), &program);
    // the last two for what a case names and nothing answers
    let hosts = format!("{},127.0.0.1,b.test,{TRUSTS_OURS}", sites.hosts().join(","));
    let args = ["fetches", shown(snapshot), shown(&project), &hosts];
    let run = Spoken::start(asking(&args));
    let got = sites.named(&run.hear());
    let got: Value =
        serde_json::from_str(&got).unwrap_or_else(|_| panic!("{case}: {got}: {}", run.hear()));
    assert_eq!(got, *expected, "{case}, by TLS: {is_tls}");
    assert_eq!(run.hear(), "ok", "{case}");
    run.hear();
    run.end();
}

/// Puts `$1` in place of the system's bundle of authorities, then is the run:
/// `sh -c <this> <binary> <bundle> <its arguments>`.
const WITH_BUNDLE: &str = r#"
set -e
mount --bind "$1" "$(readlink -f /etc/ssl/certs/ca-certificates.crt)"
shift
exec "$0" "$@"
"#;

/// The helper trusts the authorities of the system's bundle and no others, though a
/// variable of the run's names one.
pub fn authorities() {
    let snapshot = snapshot("authorities_snapshot");
    let site = Site::start_tls(Serving::default()).unwrap();
    let program = format!(
        "const said = (error) => error.cause?.message ?? error.message;
console.log(await net.fetch('{}/ok').then((response) => response.text(), said));",
        site.origin
    );
    let project = with_program("fetch_authorities", &program);
    let args = ["fetches", shown(&snapshot), shown(&project), &site.host];
    let said = |mut command: Command| {
        for name in ["SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"] {
            command.env(name, AUTHORITY);
        }
        command.env(TEST_NET_ENV, "");
        let run = Spoken::start(command);
        let said = run.hear();
        assert_eq!(run.hear(), "ok");
        run.hear();
        run.end();
        said
    };
    let is_there = Path::new("/etc/ssl/certs/ca-certificates.crt").exists();
    if is_there {
        assert_eq!(
            said(asking(&args)),
            "127.0.0.1's certificate isn't from an authority this machine trusts, or the server \
             left out a certificate between them"
        );
    }
    if !is_there || !has_namespaces() {
        println!("fetch_authorities: skipped, with no bundle to put one in place of");
        return;
    }
    for (bundle, expected) in [
        (AUTHORITY, "ok"),
        (
            "/dev/null",
            "this machine's file of certificate authorities has none in it",
        ),
    ] {
        let mut command = Command::new("unshare");
        command
            .args(["-rm", "sh", "-c", WITH_BUNDLE])
            .arg(std::env::current_exe().unwrap())
            .arg(bundle)
            .args(args);
        assert_eq!(said(command), expected);
    }
}

/// A run in no box reaches by its own process what it's granted, and nothing else.
pub fn unboxed() {
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    let (a, b) = (&a.host, &b.host);
    let program = format!(
        "const said = (error) => error.message;
console.log(await net.fetch('http://{a}/ok').then((response) => response.text(), said));
console.log(await net.fetch('http://{b}/ok').then((response) => response.text(), said));"
    );
    let project = with_program("fetch_unboxed", &program);
    let run = Spoken::start(asking(&["unboxed", shown(&project), a]));
    assert_eq!(run.hear(), "ok");
    assert_eq!(run.hear(), format!("not_granted: {b}"));
    assert_eq!(run.hear(), "ok");
    run.end();
}

/// A boxed run granted a host and given no helper is told so, and connects by no
/// other way.
pub fn unhelped() {
    let snapshot = snapshot("unhelped_snapshot");
    let project = with_program("fetch_unhelped", "console.log(net.message);");
    let run = Spoken::start(asking(&["unhelped", shown(&snapshot), shown(&project)]));
    assert_eq!(
        run.hear(),
        "net can't connect: the gro process that reaches the network for the run wasn't started, \
         which is a bug of Gro's"
    );
    assert_eq!(run.hear(), "ok");
    run.hear();
    run.end();
}

/// This binary, run again with `args` as a run whose program finds its root handle
/// as the global `net`.
pub fn asking(args: &[&str]) -> Command {
    let mut command = again(args);
    command.env(TEST_NET_ENV, "");
    command
}

/// The rest of a request is sent whole though its response is let go of and
/// collections come, and the response is collected once it's sent.
pub fn let_go() {
    let snapshot = snapshot("let_go_snapshot");
    let site = Site::start().unwrap();
    let program = format!(
        "// has V8 collect in time, by what it's told each buffer holds
const churn = () => {{
    for (let i = 0; i < 8; i++) new ArrayBuffer(1 << 26);
}};
const seen = {{ pulls_after: 0 }};
let response;
// collected by the first collection after the answer, as the response would be
let control;
await new Promise((resolve) => {{
    const body = new ReadableStream({{
        async pull(controller) {{
            await new Promise((resolve) => setTimeout(resolve, 10));
            churn();
            if (control !== undefined && control.deref() === undefined) seen.pulls_after++;
            if (seen.pulls_after < 5) return controller.enqueue(new Uint8Array([97]));
            seen.held = response.deref() !== undefined;
            controller.close();
            resolve();
        }},
        cancel() {{
            seen.cancelled = true;
            resolve();
        }},
    }}, {{ highWaterMark: 0 }});
    net.fetch('http://{}/early', {{ method: 'POST', body, duplex: 'half' }}).then((answered) => {{
        response = new WeakRef(answered);
        control = new WeakRef({{}});
    }});
}});
while (response.deref() !== undefined) {{
    await new Promise((resolve) => setTimeout(resolve, 5));
    churn();
}}
console.log(JSON.stringify(seen));",
        site.host
    );
    let project = with_program("fetch_let_go", &program);
    let args = ["fetches", shown(&snapshot), shown(&project), &site.host];
    let run = Spoken::start(asking(&args));
    assert_eq!(run.hear(), r#"{"pulls_after":5,"held":true}"#);
    assert_eq!(run.hear(), "ok");
    run.hear();
    run.end();
}

/// A host the program names and wasn't granted is listed though it's caught, and
/// one a server's redirect names isn't; a refusal nothing catches ends the run.
pub fn refusals() {
    let snapshot = snapshot("refusals_snapshot");
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    let (a, b) = (&a.host, &b.host);
    let program = format!(
        "const caught = (url) => net.fetch(url).then(() => 'fetched', (error) => error.message);
console.log(await caught('http://{a}/to/302?http%3A%2F%2F{b}%2F'));
console.log(await caught('http://named.test/'));
console.log(await caught('data:,x'));
await net.fetch('http://uncaught.test/');"
    );
    let project = with_program("fetch_refusals", &program);
    let args = ["fetches", shown(&snapshot), shown(&project), a];
    let run = Spoken::start(asking(&args));
    assert_eq!(run.hear(), format!("not_granted: {b}"));
    assert_eq!(run.hear(), "not_granted: named.test:80");
    assert_eq!(run.hear(), "not_granted: data:");
    let error = run.hear();
    assert!(
        error.starts_with("Uncaught (in promise) NetError: not_granted: uncaught.test:80"),
        "{error}"
    );
    assert_eq!(run.hear(), "not_granted: named.test:80, not_granted: data:");
    run.end();
}
