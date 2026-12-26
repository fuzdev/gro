//! A program's options and the environment its children are given: the
//! options read once and checked against the root and the grant, and the
//! environment they make.

use std::collections::{BTreeMap, BTreeSet};

use deno_core::v8;

use super::{Failure, Root, SpawnNeed, array, checked_text, element, env_name, own_option, plain};
use crate::host::copied::word_of;
use crate::host::own_data;
use crate::prose::{Conjunction, prose_list};
use crate::{CHILD_BASE_ENV, EnvPattern, EnvPatternFault, EnvVars, PassEnvGrant, ProgramGrant};

/// What a program's `pass_env` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PassEnv {
    /// These names and globs, in order.
    Patterns(Vec<EnvPattern>),
    /// The whole environment, but the names `omit_env` lists.
    All(BTreeSet<String>),
}

/// A program's options, each read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProgramOptions {
    /// `pass_env`, with `omit_env`.
    pub(super) pass: PassEnv,
    /// `env`'s values, in order, when it's given.
    pub(super) values: Option<Vec<(String, String)>>,
}

/// `options`, a program's, read and checked once, before its name
/// resolves, as the Node module's `read_program_options` reads them.
pub(super) fn read_program_options(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
) -> Result<ProgramOptions, Failure> {
    let empty = ProgramOptions {
        pass: PassEnv::Patterns(Vec::new()),
        values: None,
    };
    if options.is_undefined() {
        return Ok(empty);
    }
    let Some(object) = v8::Local::<v8::Object>::try_from(options)
        .ok()
        .filter(|_| !options.is_function() && !options.is_array())
    else {
        return Err(Failure::Type(
            "spawn program options are an object".to_owned(),
        ));
    };
    let pass = read_pass_env(scope, own_option(scope, object, "pass_env")?)?;
    let pass = read_omit_env(scope, own_option(scope, object, "omit_env")?, pass)?;
    let values = read_env_values(scope, own_option(scope, object, "env")?)?;
    Ok(ProgramOptions { pass, values })
}

/// A `pass_env` option, read element by element.
fn read_pass_env(
    scope: &v8::PinScope<'_, '_>,
    raw: Option<v8::Local<'_, v8::Value>>,
) -> Result<PassEnv, Failure> {
    let Some(raw) = raw.filter(|raw| !raw.is_undefined()) else {
        return Ok(PassEnv::Patterns(Vec::new()));
    };
    if word_of(scope, raw).as_deref() == Some("all") {
        return Ok(PassEnv::All(BTreeSet::new()));
    }
    let list = array(raw)
        .ok_or_else(|| Failure::Type("`pass_env` is an array of names or 'all'".to_owned()))?;
    let mut patterns = Vec::new();
    for index in 0..list.length() {
        let element = element(scope, list, index)?;
        let text = env_name(scope, element, "a `pass_env` entry")?;
        patterns.push(EnvPattern::parse(&text).map_err(|fault| match fault {
            EnvPatternFault::GlobAlone => {
                Failure::Type("`pass_env` glob needs a prefix: use 'all'".to_owned())
            }
            EnvPatternFault::GlobNotLast => {
                Failure::Type(format!("a `pass_env` glob ends in its one `*`: {text}"))
            }
            // what `env_name` passed names a variable
            EnvPatternFault::Name(_) => {
                Failure::Type("a `pass_env` entry names no variable".to_owned())
            }
        })?);
    }
    Ok(PassEnv::Patterns(patterns))
}

/// An `omit_env` option, read element by element, given only beside
/// `pass_env: 'all'`.
fn read_omit_env(
    scope: &v8::PinScope<'_, '_>,
    raw: Option<v8::Local<'_, v8::Value>>,
    pass: PassEnv,
) -> Result<PassEnv, Failure> {
    let Some(raw) = raw.filter(|raw| !raw.is_undefined()) else {
        return Ok(pass);
    };
    if !matches!(pass, PassEnv::All(_)) {
        return Err(Failure::Type(
            "`omit_env` is only valid with `pass_env: 'all'`".to_owned(),
        ));
    }
    let list =
        array(raw).ok_or_else(|| Failure::Type("`omit_env` is an array of names".to_owned()))?;
    let mut omitted = BTreeSet::new();
    for index in 0..list.length() {
        let element = element(scope, list, index)?;
        let name = env_name(scope, element, "an `omit_env` entry")?;
        if name.contains('*') {
            return Err(Failure::Type(format!(
                "an `omit_env` entry is an exact name, not a glob: {name}"
            )));
        }
        omitted.insert(name);
    }
    Ok(PassEnv::All(omitted))
}

/// An `env` option, read key by key: its own enumerable names, in order,
/// each value its own data.
fn read_env_values(
    scope: &v8::PinScope<'_, '_>,
    raw: Option<v8::Local<'_, v8::Value>>,
) -> Result<Option<Vec<(String, String)>>, Failure> {
    let Some(raw) = raw.filter(|raw| !raw.is_undefined()) else {
        return Ok(None);
    };
    let Some(record) = v8::Local::<v8::Object>::try_from(raw)
        .ok()
        .filter(|_| !raw.is_function() && !raw.is_array())
    else {
        return Err(Failure::Type(
            "`env` is a record of names to values".to_owned(),
        ));
    };
    if record.is_proxy() {
        return Err(plain("env"));
    }
    let keys = record
        .get_own_property_names(
            scope,
            v8::GetPropertyNamesArgs {
                mode: v8::KeyCollectionMode::OwnOnly,
                property_filter: v8::PropertyFilter::ONLY_ENUMERABLE
                    | v8::PropertyFilter::SKIP_SYMBOLS,
                index_filter: v8::IndexFilter::IncludeIndices,
                key_conversion: v8::KeyConversionMode::ConvertToString,
            },
        )
        .ok_or(Failure::Thrown)?;
    let mut values = Vec::new();
    for index in 0..keys.length() {
        let key = keys.get_index(scope, index).ok_or(Failure::Thrown)?;
        let name = env_name(scope, key, "an `env` name")?;
        let key = v8::Local::<v8::Name>::try_from(key).map_err(|_| Failure::Thrown)?;
        let value = own_data(scope, record, key)
            .map_err(|_| Failure::Thrown)?
            .ok_or_else(|| plain("env"))?;
        let value = checked_text(scope, value, &format!("the `env` value of {name}"))?;
        values.push((name, value));
    }
    Ok(Some(values))
}

/// Refuses on a narrowed root what would make a named program arbitrary
/// execution (`env`) or hand its holder the whole environment (`pass_env:
/// 'all'` and globs, which enumerate it), as the Node module does:
/// `not_granted`, needing nothing.
pub(super) fn check_narrowed_options(
    root: &Root<'_>,
    name: &str,
    options: &ProgramOptions,
) -> Result<(), Failure> {
    if !root.narrowed() {
        return Ok(());
    }
    let refused = |cause: String| Failure::NotGranted {
        program: name.to_owned(),
        cause,
        needed: None,
    };
    if options.values.is_some() {
        return Err(refused(format!(
            "a narrowed spawn can't set env for {name}: build the program at the root"
        )));
    }
    match &options.pass {
        PassEnv::All(_) => Err(refused(format!(
            "a narrowed spawn can't pass the whole environment to {name}"
        ))),
        PassEnv::Patterns(patterns) => patterns
            .iter()
            .find(|pattern| matches!(pattern, EnvPattern::Prefix(_)))
            .map_or(Ok(()), |glob| {
                Err(refused(format!(
                    "a narrowed spawn can't pass the glob {glob} to {name}: name each variable"
                )))
            }),
    }
}

/// Refuses what a confined scope's grant of `name` doesn't give it: for
/// a flag's program, what `pass_env` names beyond its forwards
/// ([`check_forwarded_names`]); for the grants table's, what `pass_env`
/// passes beyond the table's list ([`check_forwarded_names`]) or whole
/// environment ([`check_omitted_names`]), then a value `env` sets that the
/// table doesn't ([`check_env_values`]).
pub(super) fn check_forwarding(
    name: &str,
    options: &ProgramOptions,
    grant: &ProgramGrant,
) -> Result<(), Failure> {
    match grant {
        ProgramGrant::Flag { forward, unflagged } => {
            check_forwarded_names(name, options, forward, unflagged)
        }
        ProgramGrant::Table { pass_env, env } => {
            match pass_env {
                PassEnvGrant::Names(forward) => check_forwarded_names(name, options, forward, &[])?,
                PassEnvGrant::All { omit_env } => check_omitted_names(name, options, omit_env)?,
            }
            check_env_values(name, options, env)
        }
    }
}

/// Refuses what a grant of `name` that forwards the patterns `forward`
/// doesn't: `pass_env: 'all'`, which only a run granted everything, or a
/// program the grants table passes it, passes, and the names and globs none
/// of its patterns holds but an exact name of the base set, which every
/// child is given, one `not_granted` naming each of them, in `pass_env`'s
/// order, each once, and needing them all, which `--allow-run-env=` grants
/// whichever root the call was made on, so one run learns every variable
/// it lacks: a narrowed root passes on only exact names, each one its
/// program's grant decides. A program found beneath an exec root is
/// granted what the exec root forwards.
///
/// What its program-needs rows pass it, `unflagged`, it may name too, and
/// a refused glob covering any of it says which passes with no flag, since
/// a program that names `CARGO_*` often means `CARGO_HOME` alone and the
/// glob's flag would pass it the registry token.
pub(super) fn check_forwarded_names(
    name: &str,
    options: &ProgramOptions,
    forward: &[EnvPattern],
    unflagged: &[EnvPattern],
) -> Result<(), Failure> {
    match &options.pass {
        PassEnv::All(_) => Err(Failure::NotGranted {
            program: name.to_owned(),
            cause: format!(
                "{name} can't be passed the whole environment: only a run granted everything \
                 passes it"
            ),
            needed: None,
        }),
        PassEnv::Patterns(patterns) => {
            // the order `pass_env` gave, and a set beside it, so a long
            // list is read once
            let mut refused: Vec<&EnvPattern> = Vec::new();
            let mut seen: BTreeSet<&EnvPattern> = BTreeSet::new();
            for pattern in patterns {
                if in_base_set(pattern)
                    || forward
                        .iter()
                        .chain(unflagged)
                        .any(|held| held.holds(pattern))
                    || !seen.insert(pattern)
                {
                    continue;
                }
                refused.push(pattern);
            }
            if refused.is_empty() {
                return Ok(());
            }
            let free: Vec<String> = unflagged
                .iter()
                .filter(|held| refused.iter().any(|pattern| pattern.holds(held)))
                .map(ToString::to_string)
                .collect();
            let free = match free.len() {
                0 => String::new(),
                1 => format!("; {} passes with no flag", free[0]),
                _ => format!(
                    "; {} pass with no flag",
                    prose_list(&free, Conjunction::And)
                ),
            };
            let refused: Vec<String> = refused.iter().map(ToString::to_string).collect();
            Err(Failure::NotGranted {
                program: name.to_owned(),
                cause: format!(
                    "{name} isn't granted {} to be passed: --allow-run-env names what a program \
                     may be passed{free}",
                    prose_list(&refused, Conjunction::And)
                ),
                needed: Some(SpawnNeed::Forward(refused)),
            })
        }
    }
}

/// Refuses what a grant of `name` passing the whole environment but the
/// names `omitted` doesn't: `pass_env: 'all'` whose `omit_env` lacks one
/// of them, and a list that would pass one, its child given the base set
/// and `LC_ALL=C` as every list's child is, then what the list names: an
/// omitted name of the base set, `LC_ALL`, or one the list names or a glob
/// of it covers. Each is `not_granted`, naming the omitted name, the table's
/// data, needing nothing, since no flag widens the policy.
fn check_omitted_names(
    name: &str,
    options: &ProgramOptions,
    omitted: &BTreeSet<String>,
) -> Result<(), Failure> {
    let passed = match &options.pass {
        PassEnv::All(asked) => omitted.iter().find(|variable| !asked.contains(*variable)),
        PassEnv::Patterns(patterns) => omitted.iter().find(|variable| {
            variable.as_str() == "LC_ALL"
                || CHILD_BASE_ENV.contains(&variable.as_str())
                || patterns.iter().any(|pattern| pattern.covers(variable))
        }),
    };
    passed.map_or(Ok(()), |variable| {
        Err(Failure::NotGranted {
            program: name.to_owned(),
            cause: format!(
                "{name} can't be passed {variable}: its grant passes the whole environment \
                 without it"
            ),
            needed: None,
        })
    })
}

/// Refuses a value `env` sets for `name` that `held`, the table's values,
/// doesn't: a variable it doesn't hold, or one set to another value,
/// `not_granted`, needing nothing, the value never named.
fn check_env_values(
    name: &str,
    options: &ProgramOptions,
    held: &BTreeMap<String, String>,
) -> Result<(), Failure> {
    options
        .values
        .iter()
        .flatten()
        .find(|(variable, value)| held.get(variable) != Some(value))
        .map_or(Ok(()), |(variable, _)| {
            Err(Failure::NotGranted {
                program: name.to_owned(),
                cause: format!(
                    "{name} can't be set {variable} to that value: its grant sets only the \
                     values it holds"
                ),
                needed: None,
            })
        })
}

/// Whether `pattern` names a variable of the base set exactly, which
/// every child is given whatever `pass_env` names.
fn in_base_set(pattern: &EnvPattern) -> bool {
    matches!(pattern, EnvPattern::Exact(name) if CHILD_BASE_ENV.contains(&name.as_str()))
}

/// The environment a program's children are given, made of `env`, the
/// variables the embedder read for children, by `options`: the base set,
/// then what `pass_env` names, then `env`'s values, each name once, in the
/// order first set, a later value in an earlier one's place. `PATH` keeps
/// only its absolute entries.
pub(super) fn program_env(env: &EnvVars, options: &ProgramOptions) -> Vec<(String, String)> {
    let mut made: Vec<(String, String)> = Vec::new();
    let mut set = |name: &str, value: &str| {
        let value = if name == "PATH" {
            value
                .split(':')
                .filter(|entry| entry.starts_with('/'))
                .collect::<Vec<_>>()
                .join(":")
        } else {
            value.to_owned()
        };
        match made.iter_mut().find(|(held, _)| held == name) {
            Some((_, held)) => *held = value,
            None => made.push((name.to_owned(), value)),
        }
    };
    match &options.pass {
        PassEnv::All(omitted) => {
            for (name, value) in env.iter() {
                if !omitted.contains(name) {
                    set(name, value);
                }
            }
        }
        PassEnv::Patterns(patterns) => {
            for name in CHILD_BASE_ENV {
                if name == "NO_COLOR" {
                    set("LC_ALL", "C");
                }
                if let Some(value) = env.get(name) {
                    set(name, value);
                }
            }
            for pattern in patterns {
                for (name, value) in env.iter() {
                    if pattern.covers(name) {
                        set(name, value);
                    }
                }
            }
        }
    }
    for (name, value) in options.values.iter().flatten() {
        set(name, value);
    }
    made
}
