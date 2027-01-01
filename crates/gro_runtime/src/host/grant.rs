//! The check every native member and the namespace's function make first:
//! [`require`] of the grant it names, the one place a [`Granted`] token is
//! made, or, for a grant-free module's, [`require_run`]. The function that
//! makes a row's namespace checks the row's grant, named at run time, with
//! [`require_grant`].

use std::marker::PhantomData;

use crate::resolver::Capability;
use crate::runtime_state::RunState;
use crate::{
    ArgsGrant, Authority, EnvGrant, ExitGrant, FsGrant, NetGrant, SpawnGrant, StderrGrant,
    StdinGrant, StdoutGrant,
};

/// A host module's grant, as [`Grants`](crate::Grants) holds it.
pub trait Grant: 'static {
    /// The capability it grants.
    const CAPABILITY: Capability;
}

impl Grant for ArgsGrant {
    const CAPABILITY: Capability = Capability::Args;
}

impl Grant for ExitGrant {
    const CAPABILITY: Capability = Capability::Exit;
}

impl Grant for StdinGrant {
    const CAPABILITY: Capability = Capability::Stdin;
}

impl Grant for StdoutGrant {
    const CAPABILITY: Capability = Capability::Stdout;
}

impl Grant for StderrGrant {
    const CAPABILITY: Capability = Capability::Stderr;
}

impl Grant for EnvGrant {
    const CAPABILITY: Capability = Capability::Env;
}

impl Grant for FsGrant {
    const CAPABILITY: Capability = Capability::Fs;
}

impl Grant for SpawnGrant {
    const CAPABILITY: Capability = Capability::Spawn;
}

impl Grant for NetGrant {
    const CAPABILITY: Capability = Capability::Net;
}

/// Proof that the run holds the grant `G`. Its field is private to this
/// module, so only [`require`] makes one.
#[derive(Debug)]
pub struct Granted<G: Grant> {
    /// The grant proved.
    grant: PhantomData<G>,
}

/// A host function called without what it requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotGranted {
    /// The grant it names, which the runtime's authority doesn't hold, or
    /// which a runtime with no authority can't.
    Grant(Capability),
    /// Any authority at all: a grant-free module's member, or the
    /// namespace's function, called in a runtime that holds none, eval's.
    Authority,
}

impl NotGranted {
    /// What `name`, a host function or value, as `what` says, throws:
    /// a message that starts `not_granted` and names it, and the grant
    /// when it requires one.
    pub fn message(self, name: &str, what: &str) -> String {
        match self {
            Self::Grant(capability) => format!(
                "not_granted: {name} needs the grant '{capability}', which this runtime doesn't \
                 hold"
            ),
            Self::Authority => format!(
                "not_granted: {name} is a {what}, and this runtime holds no authority, so it runs \
                 none"
            ),
        }
    }
}

/// `run`, a runtime's run state, with proof that its [`Authority`] holds the
/// grant `G`, or [`NotGranted::Grant`] when it doesn't: no run state at all
/// (eval's runtime), or a confined run that isn't granted `G`. An unconfined
/// run holds every grant. The proof carries none of the grant's data: an op
/// that decides by a scope decides by the one it's handed (a handle's), never
/// by the run's.
pub fn require<G: Grant>(run: Option<&RunState>) -> Result<(&RunState, Granted<G>), NotGranted> {
    let run = run.ok_or(NotGranted::Grant(G::CAPABILITY))?;
    require_capability(run, G::CAPABILITY)?;
    Ok((run, Granted { grant: PhantomData }))
}

/// That `run`'s [`Authority`] holds `capability`, or [`NotGranted::Grant`]:
/// the one reading of the grants, which [`require`] and [`require_grant`]
/// share.
const fn require_capability(run: &RunState, capability: Capability) -> Result<(), NotGranted> {
    let granted = match &run.authority {
        Authority::Confined { project, .. } => project.holds(capability),
        Authority::Unconfined => true,
    };
    if granted {
        Ok(())
    } else {
        Err(NotGranted::Grant(capability))
    }
}

/// What a row whose grant is `grant` requires of `run`, named at run time:
/// that grant, as [`require`] checks it, or nothing, for a grant-free row.
/// For the function that serves every row with native members, which learns the row
/// from the script that calls it; it makes no token.
pub fn require_grant(run: &RunState, grant: Option<Capability>) -> Result<(), NotGranted> {
    grant.map_or(Ok(()), |capability| require_capability(run, capability))
}

/// What a grant-free module's member, and the namespace's function, require: `run`, a runtime's run state,
/// whatever it grants, which every run has and eval's runtime doesn't, or
/// [`NotGranted::Authority`]. No grant is read: the module needs none.
pub fn require_run(run: Option<&RunState>) -> Result<&RunState, NotGranted> {
    run.ok_or(NotGranted::Authority)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use deno_core::{JsRuntime, RuntimeOptions};

    use super::*;
    use crate::Grants;
    use crate::host::HostData;
    use crate::host::later::testing::event_loop;
    use crate::policy::{AcceptedGrants, AcceptedPackage, Installed};
    use crate::runtime_state::testing::run_state;

    /// What a package is accepted grants a run nothing: every native check is
    /// of the run's own grants, whichever module the call came from.
    #[test]
    fn an_acceptance_grants_the_run_nothing() {
        let packages = vec![AcceptedPackage {
            name: "dep".to_owned(),
            installed: Installed::At(PathBuf::from("/p/node_modules/dep")),
            accepted: AcceptedGrants {
                args: Some(ArgsGrant {}),
                ..AcceptedGrants::default()
            },
        }];
        // V8 posts a task with a delay to it where the machine is loaded, and aborts with none
        let event_loop = event_loop();
        let _entered = event_loop.enter();
        let runtime = JsRuntime::new(RuntimeOptions::default());
        for granted in [false, true] {
            let authority = Authority::Confined {
                project: Grants {
                    args: granted.then_some(ArgsGrant {}),
                    ..Grants::default()
                },
                packages: packages.clone(),
            };
            let run = run_state(&runtime, authority, HostData::default());
            assert_eq!(require::<ArgsGrant>(Some(&run)).is_ok(), granted);
            assert_eq!(require_grant(&run, Some(Capability::Args)).is_ok(), granted);
        }
    }

    /// With no run state, as in eval's runtime, a check refuses: for the
    /// grant it names, or, for a grant-free module's, for the authority.
    #[test]
    fn no_run_state_passes_no_check() {
        assert_eq!(
            require::<ArgsGrant>(None).map(drop).unwrap_err(),
            NotGranted::Grant(Capability::Args)
        );
        assert_eq!(
            require_run(None).map(drop).unwrap_err(),
            NotGranted::Authority
        );
    }
}
