use gro_sys::signal::{FORWARDED_CHILDREN, GUARDED_GROUPS, Unreserved};

use super::{Unspawned, signal_name, unreserved_why};
use crate::confine::ConfineError;
use crate::confine::program::ProgramBoxError;

/// A launch that failed says why as its `launch_failed`'s text: the
/// steps every launch takes as they've always said it, and a launch in
/// a box, whose thread couldn't install the box, with each cause its
/// message doesn't hold already, or couldn't start.
#[test]
fn a_launch_that_failed_says_which_step() {
    let os = std::io::Error::from_raw_os_error;
    assert_eq!(
        Unspawned::Unreserved {
            why: Unreserved::Ending,
            grouped: true
        }
        .to_string(),
        "a signal is ending the run"
    );
    assert_eq!(
        Unspawned::Spawn(os(libc::ENOENT)).to_string(),
        "No such file or directory (os error 2)"
    );
    assert_eq!(
        Unspawned::Pidfd(os(libc::EMFILE)).to_string(),
        "it couldn't be held by its pidfd: Too many open files (os error 24)"
    );
    assert_eq!(
        Unspawned::Arm(os(libc::EINVAL)).to_string(),
        "its slot of the signal handler's tables couldn't be armed: Invalid argument (os \
             error 22)"
    );
    assert_eq!(
        Unspawned::Restricted(ProgramBoxError::Duplicate(os(libc::EMFILE))).to_string(),
        "its box couldn't be installed on the thread that starts it: failed to duplicate \
             the program's box's ruleset: Too many open files (os error 24)"
    );
    assert_eq!(
        Unspawned::Restricted(ProgramBoxError::Landlock(ConfineError::LandlockPartial)).to_string(),
        "its box couldn't be installed on the thread that starts it: the kernel enforced \
             the box's Landlock rules only in part, so none can be relied on"
    );
    assert_eq!(
        Unspawned::Thread(os(libc::EAGAIN)).to_string(),
        "the thread that starts it in its box couldn't be started: Resource temporarily \
             unavailable (os error 11)"
    );
    assert_eq!(
        Unspawned::HandOffRefused(os(libc::EPERM)).to_string(),
        "the kernel refuses its box's thread a signal to the run's main thread, which a \
             signal ending the run is handed on to, so a child started there could outlive the \
             run: Operation not permitted (os error 1)"
    );
}

/// A launch refused once a signal is ending the run says so, whichever
/// table it would take a slot of, and one refused at a table's cap
/// names the cap.
#[test]
fn a_launch_refused_as_the_run_ends_says_so_and_one_at_a_cap_names_it() {
    for grouped in [true, false] {
        assert_eq!(
            unreserved_why(Unreserved::Ending, grouped),
            "a signal is ending the run"
        );
    }
    assert_eq!(
        unreserved_why(Unreserved::Full, true),
        format!("the run guards {GUARDED_GROUPS} process groups, the most it holds at once")
    );
    assert_eq!(
        unreserved_why(Unreserved::Full, false),
        format!(
            "the run holds {FORWARDED_CHILDREN} children in its own group, the most it holds \
                 at once"
        )
    );
}

/// A signal is named as Node names it, a real-time one past Node's
/// names by its place after `SIGRTMIN`, and one of neither by its
/// number.
#[test]
fn a_signal_is_named_as_node_names_it_and_a_real_time_one_by_sigrtmin() {
    assert_eq!(signal_name(libc::SIGTERM), "SIGTERM");
    assert_eq!(signal_name(libc::SIGKILL), "SIGKILL");
    assert_eq!(signal_name(libc::SIGABRT), "SIGABRT");
    assert_eq!(signal_name(libc::SIGIO), "SIGIO");
    assert_eq!(signal_name(libc::SIGSYS), "SIGSYS");
    assert_eq!(signal_name(libc::SIGRTMIN()), "SIGRTMIN+0");
    assert_eq!(signal_name(libc::SIGRTMIN() + 1), "SIGRTMIN+1");
    assert_eq!(
        signal_name(libc::SIGRTMAX()),
        format!("SIGRTMIN+{}", libc::SIGRTMAX() - libc::SIGRTMIN())
    );
    assert_eq!(signal_name(32), "SIG32");
    assert_eq!(signal_name(0), "SIG0");
}
