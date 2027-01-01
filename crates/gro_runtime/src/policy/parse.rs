//! Parsing the policy file: the JSON value as the policy reads it, and the
//! shape of its `packages` and `tasks` entries, each fault naming its JSON
//! path.

use std::collections::HashSet;
use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

use super::{
    AcceptedGrants, INVOKES, LISTABLE, PACKAGES, PackageFsGrant, PackageNetGrant, Policy,
    PolicyFault, PolicyTask, TASKS, acceptable_text, directory_fault, is_acceptable, listable_text,
    name_fault, package_path, task_entry_path, task_key_fault,
};
use crate::host::net::hosts::{GrantFault, HostFault, HostList, InvalidGrant};
use crate::resolver::{BUILTINS, Capability, UNBUILT_HOST_MODULES, gro_module_path};
use crate::{ArgsGrant, ExitGrant, StderrGrant, StdinGrant, StdoutGrant};

/// A JSON value as the policy reads one: an object's members in order, a key
/// given twice kept twice, so the reading of it decides nothing.
enum Node {
    /// An object.
    Object(Vec<(String, Self)>),
    /// An array.
    Array(Vec<Self>),
    /// A string.
    Text(String),
    /// `true`.
    True,
    /// Anything else.
    Other,
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NodeVisitor)
    }
}

/// [`Node`]'s visitor.
struct NodeVisitor;

impl<'de> Visitor<'de> for NodeVisitor {
    type Value = Node;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
        let mut members = Vec::new();
        while let Some(member) = map.next_entry()? {
            members.push(member);
        }
        Ok(Node::Object(members))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
        let mut elements = Vec::new();
        while let Some(element) = seq.next_element()? {
            elements.push(element);
        }
        Ok(Node::Array(elements))
    }

    fn visit_bool<E>(self, value: bool) -> Result<Node, E> {
        Ok(if value { Node::True } else { Node::Other })
    }

    fn visit_i64<E>(self, _: i64) -> Result<Node, E> {
        Ok(Node::Other)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Node, E> {
        Ok(Node::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Node, E> {
        Ok(Node::Other)
    }

    fn visit_str<E>(self, value: &str) -> Result<Node, E> {
        Ok(Node::Text(value.to_owned()))
    }

    fn visit_unit<E>(self) -> Result<Node, E> {
        Ok(Node::Other)
    }
}

/// The policy `bytes` holds.
///
/// # Errors
///
/// Returns the first fault in it, in the file's order, naming its JSON path.
pub fn parse_policy(bytes: &[u8]) -> Result<Policy, PolicyFault> {
    let shape = |text: String| Err(PolicyFault::Shape(text));
    let top = match serde_json::from_slice(bytes).map_err(PolicyFault::Json)? {
        Node::Object(members) => members,
        Node::Array(_) | Node::Text(_) | Node::True | Node::Other => {
            return shape("it must be an object".to_owned());
        }
    };
    if top.is_empty() {
        return shape(format!(
            "it accepts nothing: name \"{PACKAGES}\" or \"{TASKS}\", or remove the file"
        ));
    }
    let mut packages: Option<Vec<(String, Node)>> = None;
    let mut tasks: Option<Vec<(String, Node)>> = None;
    let mut tasks_first = false;
    for (key, value) in top {
        let section = match key.as_str() {
            PACKAGES => &mut packages,
            TASKS => {
                tasks_first |= packages.is_none();
                &mut tasks
            }
            _ => {
                return shape(format!(
                    "{} isn't a key here: the ones taken are \"{PACKAGES}\" and \"{TASKS}\"",
                    key_path("", &key)
                ));
            }
        };
        if section.is_some() {
            return shape(format!("{key} is given twice"));
        }
        let Node::Object(members) = value else {
            return shape(format!("{key} must be an object"));
        };
        *section = Some(members);
    }
    let mut policy = Policy::default();
    let (packages, tasks) = (packages.unwrap_or_default(), tasks.unwrap_or_default());
    if tasks_first {
        policy.tasks = parse_tasks(tasks)?;
        policy.packages = parse_packages(packages)?;
    } else {
        policy.packages = parse_packages(packages)?;
        policy.tasks = parse_tasks(tasks)?;
    }
    Ok(policy)
}

/// What each package of `entries`, the file's `packages`, is accepted, or
/// the first fault.
fn parse_packages(
    entries: Vec<(String, Node)>,
) -> Result<Vec<(String, AcceptedGrants)>, PolicyFault> {
    let mut packages = Vec::new();
    let mut names = HashSet::new();
    for (name, entry) in entries {
        let path = package_path(&name);
        if let Some(fault) = name_fault(&name) {
            return Err(PolicyFault::Shape(format!("{path} {}", fault.text())));
        }
        if !names.insert(name.clone()) {
            return Err(PolicyFault::Shape(format!("{path} is given twice")));
        }
        let Node::Object(grants) = entry else {
            return Err(PolicyFault::Shape(format!("{path} must be an object")));
        };
        let accepted = parse_grants(&path, grants).map_err(PolicyFault::Shape)?;
        packages.push((name, accepted));
    }
    Ok(packages)
}

/// Each task of `entries`, the file's `tasks`, by its key, or the first
/// fault.
fn parse_tasks(entries: Vec<(String, Node)>) -> Result<Vec<(String, PolicyTask)>, PolicyFault> {
    let mut tasks = Vec::new();
    let mut keys = HashSet::new();
    for (key, entry) in entries {
        let path = task_entry_path(&key);
        if task_key_fault(&key).is_some() {
            return Err(PolicyFault::Shape(format!(
                "{path} names no task a policy can list: a task is names joined by \"/\", \
                 relative to the project root, ending in .task.ts or .task.js, with no empty \
                 name, control character, \".\", \"..\", \"\\\", or glob character (*, ?, [, {{), \
                 none starting with \"~\", and none named node_modules, whose tasks run on the \
                 Node gro"
            )));
        }
        if !keys.insert(key.clone()) {
            return Err(PolicyFault::Shape(format!("{path} is given twice")));
        }
        let task = parse_task(&path, entry).map_err(PolicyFault::Shape)?;
        tasks.push((key, task));
    }
    Ok(tasks)
}

/// The task entry at the JSON path `path`, `value`, or what's wrong with it:
/// an object whose one key, `invokes`, is an object naming each builtin the
/// task may invoke, each of [`LISTABLE`], once, with `{}`; `{}` invokes none.
fn parse_task(path: &str, value: Node) -> Result<PolicyTask, String> {
    let Node::Object(members) = value else {
        return Err(format!("{path} must be an object"));
    };
    let mut task = PolicyTask::default();
    let mut invokes_seen = false;
    for (key, value) in members {
        let key_path = key_path(path, &key);
        if key != INVOKES {
            return Err(format!(
                "{key_path} isn't a key here: the only one is \"{INVOKES}\""
            ));
        }
        if invokes_seen {
            return Err(format!("{key_path} is given twice"));
        }
        invokes_seen = true;
        let Node::Object(invokes) = value else {
            return Err(format!(
                "{key_path} must be an object, each key a builtin the task may invoke"
            ));
        };
        if invokes.is_empty() {
            return Err(format!(
                "{key_path} lists nothing: name a builtin or remove it"
            ));
        }
        for (name, options) in invokes {
            let invoke_path = self::key_path(&key_path, &name);
            if !LISTABLE.contains(&name.as_str()) {
                return Err(format!(
                    "{invoke_path} is no builtin a listed task invokes: it invokes only {}",
                    listable_text()
                ));
            }
            if task.invokes.contains(&name) {
                return Err(format!("{invoke_path} is given twice"));
            }
            let Node::Object(options) = options else {
                return Err(format!("{invoke_path} must be {{}}"));
            };
            if let Some((option, _)) = options.first() {
                return Err(format!(
                    "{} isn't a key here: an invoke takes no options",
                    self::key_path(&invoke_path, option)
                ));
            }
            task.invokes.push(name);
        }
    }
    Ok(task)
}
/// What the entry at the JSON path `path`, holding `members`, accepts, or
/// what's wrong with it.
fn parse_grants(path: &str, members: Vec<(String, Node)>) -> Result<AcceptedGrants, String> {
    if members.is_empty() {
        return Err(format!(
            "{path} accepts nothing: name a grant or remove the entry"
        ));
    }
    let mut accepted = AcceptedGrants::default();
    for (key, value) in members {
        let grant_path = key_path(path, &key);
        let capability = match Kind::of(&key) {
            Kind::Acceptable(capability) => capability,
            Kind::NotYet => {
                return Err(format!(
                    "{grant_path} can't be accepted for a package yet, only {} can",
                    acceptable_text()
                ));
            }
            Kind::GrantFree => {
                return Err(format!(
                    "{grant_path} needs no grant, so every package may import it: remove it"
                ));
            }
            Kind::Unknown => {
                return Err(format!(
                    "{grant_path} is no kind of grant: a package can be accepted {}",
                    acceptable_text()
                ));
            }
        };
        if accepted.accepts(capability) {
            return Err(format!("{grant_path} is given twice"));
        }
        if capability == Capability::Fs {
            accepted.fs = Some(parse_fs(&grant_path, value)?);
            continue;
        }
        if capability == Capability::Net {
            accepted.net = Some(parse_net(&grant_path, value)?);
            continue;
        }
        if !matches!(value, Node::True) {
            return Err(format!("{grant_path} must be true"));
        }
        match capability {
            Capability::Args => accepted.args = Some(ArgsGrant {}),
            Capability::Exit => accepted.exit = Some(ExitGrant {}),
            Capability::Stdin => accepted.stdin = Some(StdinGrant {}),
            Capability::Stdout => accepted.stdout = Some(StdoutGrant {}),
            Capability::Stderr => accepted.stderr = Some(StderrGrant {}),
            // `fs` and `net` are read above, and none other is acceptable
            Capability::Fs | Capability::Env | Capability::Spawn | Capability::Net => {}
        }
    }
    Ok(accepted)
}

/// The keys an entry's `fs` takes, as a message lists them.
const FS_KEYS: &str = "\"read\", \"write\", and \"temp\"";

/// What an entry's `fs` at the JSON path `path`, `value`, accepts, or
/// what's wrong with it: an object of `read` and `write`, each a list of
/// directories ([`directory_fault`]), each named once, every written one at
/// or beneath a read one, and `temp`, `true`.
fn parse_fs(path: &str, value: Node) -> Result<PackageFsGrant, String> {
    let Node::Object(members) = value else {
        return Err(format!("{path} must be an object of {FS_KEYS}"));
    };
    if members.is_empty() {
        return Err(format!(
            "{path} accepts nothing: name a directory or temp, or remove it"
        ));
    }
    let mut fs = PackageFsGrant::default();
    let mut seen: Vec<String> = Vec::new();
    for (key, value) in members {
        let key_path = key_path(path, &key);
        if !matches!(key.as_str(), "read" | "write" | "temp") {
            return Err(format!(
                "{key_path} isn't a key here: the ones taken are {FS_KEYS}"
            ));
        }
        if seen.contains(&key) {
            return Err(format!("{key_path} is given twice"));
        }
        seen.push(key.clone());
        match key.as_str() {
            "temp" if matches!(value, Node::True) => fs.temp = true,
            "temp" => return Err(format!("{key_path} must be true")),
            "read" => fs.read = parse_directories(&key_path, value)?,
            _ => fs.write = parse_directories(&key_path, value)?,
        }
    }
    let read_path = key_path(path, "read");
    for (at, dir) in fs.write.iter().enumerate() {
        if !fs.read.iter().any(|read| directory_holds(read, dir)) {
            return Err(format!(
                "{}[{at}] is at or beneath no directory {read_path} names: a package is accepted \
                 a write only where it's accepted a read",
                key_path(path, "write")
            ));
        }
    }
    Ok(fs)
}

/// The directories the list at the JSON path `path`, `value`, names, or
/// what's wrong with it.
fn parse_directories(path: &str, value: Node) -> Result<Vec<String>, String> {
    let Node::Array(elements) = value else {
        return Err(format!("{path} must be an array of directories"));
    };
    if elements.is_empty() {
        return Err(format!(
            "{path} lists nothing: name a directory or remove it"
        ));
    }
    let mut dirs: Vec<String> = Vec::new();
    for (at, element) in elements.into_iter().enumerate() {
        let Node::Text(dir) = element else {
            return Err(format!("{path}[{at}] must be a string"));
        };
        if directory_fault(&dir) {
            return Err(format!(
                "{path}[{at}] names no directory a package can be accepted: a directory is \".\" \
                 or names joined by \"/\", relative to the project root, with no empty name, \
                 control character, \".\", \"..\", \"\\\", or glob character (*, ?, [, {{), and \
                 none starting with \"~\""
            ));
        }
        if dirs.contains(&dir) {
            return Err(format!("{path}[{at}] is given twice"));
        }
        dirs.push(dir);
    }
    Ok(dirs)
}

/// An entry's `net`'s one key.
const HOSTS: &str = "hosts";

/// What an entry's `net` at the JSON path `path`, `value`, accepts, or what's
/// wrong with it: an object whose one key, `hosts`, lists hosts as
/// `--allow-net=` does ([`HostList::parse`]), at least one, each written once, with a
/// plain name ([`HostList::plainly_named`]), and only as it's read
/// ([`HostList::misspelled`]).
///
/// The plain name and the one spelling make the file a review signal: what's reviewed is what's
/// accepted, where the flag takes every spelling, typed by whoever runs it.
///
/// No fault shows what's written there, which can be a URL, credentials and all;
/// one for a spelling shows what was read as a host.
fn parse_net(path: &str, value: Node) -> Result<PackageNetGrant, String> {
    let Node::Object(members) = value else {
        return Err(format!(
            "{path} must be an object, like {{\"{HOSTS}\": [\"example.com\"]}}"
        ));
    };
    let hosts_path = key_path(path, HOSTS);
    let mut hosts = None;
    for (key, value) in members {
        if key != HOSTS {
            return Err(format!(
                "{path} has a key that isn't \"{HOSTS}\", the only one it takes"
            ));
        }
        if hosts.is_some() {
            return Err(format!("{hosts_path} is given twice"));
        }
        hosts = Some(parse_hosts(&hosts_path, value)?);
    }
    let hosts = hosts.ok_or_else(|| {
        format!("{path} accepts nothing: list hosts in its \"{HOSTS}\", or remove it")
    })?;
    Ok(PackageNetGrant { hosts })
}

/// The hosts the list at the JSON path `path`, `value`, names, or what's wrong
/// with it.
fn parse_hosts(path: &str, value: Node) -> Result<HostList, String> {
    let Node::Array(elements) = value else {
        return Err(format!("{path} must be an array of hosts"));
    };
    if elements.is_empty() {
        return Err(format!(
            "{path} lists nothing: name a host, or remove net from the entry"
        ));
    }
    let mut hosts: Vec<String> = Vec::new();
    for (at, element) in elements.into_iter().enumerate() {
        let Node::Text(host) = element else {
            return Err(format!("{path}[{at}] must be a string"));
        };
        if hosts.contains(&host) {
            return Err(format!("{path}[{at}] is given twice"));
        }
        hosts.push(host);
    }
    let listed = || hosts.iter().map(String::as_str);
    let parsed = HostList::parse(listed())
        .and_then(|parsed| HostList::plainly_named(listed()).map(|()| parsed));
    let parsed = parsed.map_err(|InvalidGrant { index, fault }| {
        let fault = match fault {
            GrantFault::BlockedPort(port) => {
                return format!("{path}[{index}] has a port net.fetch never reaches: {port}");
            }
            GrantFault::Host(fault) => fault,
        };
        let fault = match fault {
            HostFault::Empty => "is empty: name a host, as example.com or example.com:8080",
            HostFault::Scheme => {
                "has a scheme: name the host alone, as example.com, which accepts http and https"
            }
            HostFault::MoreThanAHost => {
                "holds more than a host, like a path or credentials: name it as example.com or \
                 example.com:8080"
            }
            HostFault::Port => "has a port that isn't a number up to 65535",
            HostFault::UnbracketedIpv6 => {
                "is an IPv6 address without its brackets: write it like [::1] or [::1]:3000"
            }
            HostFault::Glob => {
                "has a '*' out of place: one stands alone, for every host at a public address, or \
                 is the whole first part of a name, like '*.example.com'"
            }
            HostFault::NotAHost => "isn't a hostname or hostname:port",
        };
        format!("{path}[{index}] {fault}")
    })?;
    // after every other fault, so what's shown was read as a host
    match HostList::misspelled(listed()) {
        Some((index, read)) => Err(format!(
            "{path}[{index}] is read as {read}: write it that way"
        )),
        None => Ok(parsed),
    }
}

/// Whether the accepted directory `outer` is `inner` or holds it, by their
/// text, `.` holding every one.
fn directory_holds(outer: &str, inner: &str) -> bool {
    outer == "."
        || inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What a key of an entry names.
enum Kind {
    /// A grant a package can be accepted.
    Acceptable(Capability),
    /// A grant, or a host module not built yet, that no package can be.
    NotYet,
    /// A host module that needs no grant.
    GrantFree,
    /// Nothing.
    Unknown,
}

impl Kind {
    /// What `key` names: a host module, by its file's name without the
    /// extension, as a grant is named.
    fn of(key: &str) -> Self {
        let builtin = BUILTINS.iter().find(|builtin| {
            gro_module_path(builtin.specifier).and_then(|file| file.strip_suffix(".ts"))
                == Some(key)
        });
        match builtin.map(|builtin| builtin.grant) {
            Some(Some(capability)) if is_acceptable(capability) => Self::Acceptable(capability),
            Some(Some(_)) => Self::NotYet,
            Some(None) => Self::GrantFree,
            None if UNBUILT_HOST_MODULES
                .iter()
                .any(|stem| gro_module_path(stem) == Some(key)) =>
            {
                Self::NotYet
            }
            None => Self::Unknown,
        }
    }
}

/// The JSON path of the member `key` of the object at `path`, the empty path
/// the top level's.
fn key_path(path: &str, key: &str) -> String {
    let plain = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    match (plain, path.is_empty()) {
        (true, true) => key.to_owned(),
        (true, false) => format!("{path}.{key}"),
        (false, _) => format!("{path}[{}]", serde_json::Value::from(key)),
    }
}
