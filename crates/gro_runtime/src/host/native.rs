//! Native members: a builtin's exports, and the methods of its handles, as
//! functions and values the host makes, natively, the first time a run
//! imports the builtin, so neither a start nor a call pays for a script's
//! shell or an op of its own.
//!
//! Every native member is declared through `native_members!`, which lists
//! it in [`NATIVE_MEMBERS`](super::NATIVE_MEMBERS), the one table the host
//! makes members from, with its builtin, its name, where it goes (the
//! namespace, or the prototype of a kind of handle), what it is, and the
//! grant it requires. A member is a function, of a `length`, which is how
//! many arguments it declares, or a value, made once with the namespace:
//! the data a row exports, a handle the host makes of a prototype it made
//! with the namespace (`env`'s root), or a class the host makes
//! (`error_class.rs`). The callback the macro writes for a function checks
//! the grant first, as a host op does (`grant.rs`):
//! [`require`](super::grant::require) of the grant it names, or, for a
//! grant-free module's member,
//! [`require_authority`](super::grant::require_authority), throwing
//! `not_granted` through the scope before the body runs. Then it
//! hands the body its receiver, for a method, and each argument as the JS
//! value passed, never converted, so the body reads each natively and runs
//! no code of a caller's, as a host op's does; and throws what the body
//! throws, the host's error classes and the realm's `TypeError` and
//! `RangeError` among them, through the scope. A member's body is the
//! member's result, `None` when it has none or when it threw. A value's
//! maker makes the same check first, behind the namespace op's of the row.
//!
//! A member that throws a host error declares the family whose error it
//! throws, `throws FAMILY(name)`, and an error row's class declares the
//! family it is, `class FAMILY(name)`. The table lists the family, and the
//! member's body is given a
//! [`DeclaredFamily`](super::error_class::DeclaredFamily) of it under
//! `name`: only the macro makes one, and throwing the family's error or
//! making its class takes one. A row with a member that declares a family
//! hands the realm's `Error` over ([`hands_over_error`]), so the rows that
//! do are read from the table, never listed.
//!
//! A row's script reaches its namespace through one op, `op_gro_namespace`,
//! which serves every row. The op takes the row, and the holder the
//! namespace is for, from the script that calls it, the backing script
//! `deno_core` compiled under the row's specifier from the table, or under
//! an instance's from the run's table of instances, never from an argument,
//! so no row's script can ask for another's, nor an instance's for another
//! holder's ([`calling_row`]). It checks the row's grant
//! ([`require_grant`]), takes, from a row that hands it over, the realm's
//! `Error`, which the run holds for the error classes, and returns the
//! namespace the run holds for that row and holder, or makes it and holds it
//! ([`NativeNamespaces`]).
//!
//! A holder is the project, or a package the run's policy file accepts a
//! grant with a scope for (`fs`), whose imports of the row resolve to an
//! instance of it, declared as the run starts (`bootstrap.rs`'s
//! `Instances`): a namespace of its own over the row's prototypes, so a
//! handle's methods are one set whoever made it, and each handle acts as the
//! holder whose namespace made it, wherever it goes ([`Holder`]). Making a
//! row's first namespace makes each kind of handle's prototype, a
//! null-prototype record of its methods, and then the namespace, a
//! null-prototype record of its exports and the `default` every builtin has,
//! `undefined`; a later holder's reuses the row's prototypes. A kind whose
//! members bind no receiver is a record's, the holder's own (`fs`'s root):
//! it's made with each namespace, its functions carrying their holder as
//! their data, as the namespace's own functions do, which a member declared
//! `bound holder` reads. Each function is frozen, named, of its `length`, and
//! not a constructor, and each record is frozen. Nothing is held until the
//! namespace is whole, so a first import ended early holds nothing and the
//! next makes it all again, and every import after one that ran finds the
//! same members, the one namespace of the row the run holds for the holder. A
//! factory makes its handles of the prototype the run holds ([`prototype`]),
//! and a value of the prototype being made with it ([`Prototypes`]).
//!
//! Nothing at compile time makes a native function come from the table:
//! the tests are the check. One fails on a native function or callback
//! made anywhere in the code of the crates linked into the binary
//! (`gro_runtime`, `gro_cli`, `gro_v8`, `gro_sys`) but here and the error
//! classes (`error_class.rs`), read from the source by the type every native
//! callback names and by each API that makes one, or on a promise's
//! resolver made anywhere but here and `later.rs`; one on a member that
//! runs without its grant or without an authority, or whose body ran before
//! its refusal; one on a value made with no authority or without its
//! grant; one on a member whose grant isn't its row's; one on the
//! namespace op answering a script that isn't the row's or an instance's; one on a
//! namespace whose exports or a prototype whose methods aren't the table's,
//! or a function or record that isn't frozen; one on a declared family
//! made anywhere but by the macro, read from the source as the makers of
//! a native function are; and the table is pinned in
//! `tests/native_members.txt`, which `src/test/builtin_types.test.ts`
//! holds to each row's Node module: the same exports, each the same kind
//! of member, each kind of handle's methods those of the Node module's
//! interface the kind is named for, and each function of a `length` its
//! declaration allows.
//!
//! A kind of handle can extend another (`FsDir` over `FsReadDir`): its
//! prototype's prototype is the parent's, made first ([`kinds_in_order`]),
//! and the parent's methods take its handles, which hold the parent's brand
//! too (`handle.rs`). A kind's fields are the own data its handles hold
//! (an `FsReadDir`'s `path`), pinned beside the members. A kind whose
//! functions take no receiver, declared `on KIND` with no receiver bound,
//! is a record's (`fs`'s root): the host makes its one object of its
//! members for each holder, values among them, made after every kind whose
//! record holds none, so a value can be a handle of one (`fs.project`), and
//! the export declared a handle of the kind is that record. A function of
//! one, or an export, declared `bound holder` is given the holder its record
//! or namespace was made for, and a value's maker is given it always; a
//! method that binds a receiver goes on a prototype every holder shares and
//! carries none, so the tests refuse one declared `bound holder`. A member
//! declared `async` returns a promise the host settles before returning it
//! ([`settle`]), and one declared `later` returns one pending, which the host
//! settles in a later turn, once the member's work, on a thread or a task of
//! the event loop's runtime, has its result (`later.rs`, which owns the
//! rules).
//!
//! A member can be keyed by a well-known symbol in place of a name,
//! declared `fn [ASYNC_ITERATOR](..)` ([`WellKnownSymbol`]): its record
//! is keyed by the symbol V8 holds for the isolate, or, for
//! `Symbol.asyncDispose`, which `rusty_v8` binds no getter for, the one the
//! run read from the realm as it started, before any code of a program's
//! ran ([`NativeNamespaces::new`]), never one a program can replace, and
//! its function named as JS names a method of that key
//! (`[Symbol.asyncIterator]`), as the table lists it. And a member can read
//! arguments past its `length`, each written in brackets after the others,
//! `fn list(state; scope, [path])`, as a defaulted parameter is left out of
//! a JS function's `length`; one not passed is `undefined`. An iterator
//! whose work waits for its first `next()`, as an async generator's does
//! (`fs`'s `list`), is a handle whose state is a record of the host's that
//! its methods change, under its brand, which no JS holds. A handle with
//! native state, `blake3`'s hasher or `tsv`'s ignore stack, holds a number
//! naming it in a `NativeTable` (`handle.rs`), whose weak reference to the
//! handle drops it once the handle is collected.
//!
//! What the form doesn't have yet: for a
//! `later` member, a call's work cancelled with its promise settled early,
//! an `AbortSignal` read natively, an entry left uncounted so it doesn't
//! hold the event loop open (Node's `unref`), and a bounded pool for work
//! moved off the thread in place of a thread a call.

use std::cell::RefCell;

use deno_core::{JsRuntime, OpState, v8};

use super::error_class::{ErrorClasses, ErrorFamily};
use super::grant::require_grant;
use super::handle::HandleKind;
use super::{NO_ERROR_CLASSES, name, throw_error, throw_type_error};
use crate::bootstrap::{BACKING_SPECIFIERS, Instances};
#[cfg(test)]
use crate::resolver::Capability;
use crate::resolver::{BUILTINS, Builtin};

/// What a member throws when the runtime's state is borrowed mutably as it
/// runs, which no host code does while JS runs.
pub const STATE_BUSY: &str = "the host's state is in use, so a native member can't run";

/// What the namespace op throws to a caller that is no row's backing
/// script.
const NOT_A_ROW: &str = "a namespace is asked for by a builtin's own script";

/// What a member declared `bound holder` throws when its function was made
/// with no holder, which only a function made outside a namespace is.
pub const NO_HOLDER: &str = "this function was made with no holder to act as";

/// What the namespace op throws for a value handed over as the realm's
/// `Error` by a row whose members declare no error family.
const NOT_HANDED: &str = "a row whose members declare no error family hands over no Error";

/// What making a member keyed by `Symbol.asyncDispose` throws when the run
/// holds none, which only a runtime started without reading it meets.
const NO_ASYNC_DISPOSE: &str = "the run holds no Symbol.asyncDispose to key a member by";

/// What the namespace op throws in a runtime started without the holder
/// of the namespaces, which only a runtime made outside a run's start is.
const NO_NAMESPACES: &str = "this runtime was started without the native namespaces' holder";

/// What a value of a row throws when the row makes no handles of `kind`.
fn no_prototype(kind: &HandleKind) -> String {
    format!(
        "the host made no prototype of {} with this namespace",
        kind.brand
    )
}

/// Where a native member goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The builtin's namespace, as one of its exports.
    Export,
    /// The prototype of a kind of handle the builtin makes, as one of its
    /// methods, called on a handle as its receiver.
    Method(&'static HandleKind),
}

/// Whom a namespace is for, and so whom each handle its members make acts
/// as, wherever the handle goes: the project, or a package the run's policy
/// file accepts a grant with a scope for, by its place in
/// [`Authority::Confined`](crate::Authority)'s `packages`. A holder is read
/// from the table of instances the run declared as it started, by the
/// backing script that asks, never from a name a script gives
/// ([`calling_row`]), and carried by the functions and handles the host
/// makes for it, data no JS holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Holder(u32);

impl Holder {
    /// The project's own modules.
    pub const PROJECT: Self = Self(0);

    /// The package at `index` in the run's accepted packages, `None` past
    /// the most a holder numbers.
    pub fn package(index: usize) -> Option<Self> {
        index
            .checked_add(1)
            .and_then(|number| u32::try_from(number).ok())
            .map(Self)
    }

    /// The holder `number` names, as a function's or a handle's data holds
    /// it.
    pub const fn of_number(number: u32) -> Self {
        Self(number)
    }

    /// The number a function's or a handle's data holds it as.
    pub const fn number(self) -> u32 {
        self.0
    }

    /// Its package's place in the run's accepted packages, `None` for the
    /// project.
    pub fn package_index(self) -> Option<usize> {
        self.0
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
    }
}

/// The holder the function `args` calls was made for, its data, or `None`
/// with a `TypeError` thrown when it was made with none ([`NO_HOLDER`]).
pub fn holder_of(
    scope: &v8::PinScope<'_, '_>,
    args: &v8::FunctionCallbackArguments<'_>,
) -> Option<Holder> {
    let holder = v8::Local::<v8::Uint32>::try_from(args.data())
        .ok()
        .map(|number| Holder(number.value()));
    if holder.is_none() {
        throw_type_error(scope, NO_HOLDER);
    }
    holder
}

/// The prototypes a row's namespace is being made with, each kind's, for a
/// value made with it to make a handle of: what [`prototype`] gives once the
/// namespace is held.
pub struct Prototypes<'s>(Vec<(&'static HandleKind, v8::Local<'s, v8::Object>)>);

impl<'s> Prototypes<'s> {
    /// None, for a test that makes a value with no namespace.
    #[cfg(test)]
    pub const fn none() -> Self {
        Self(Vec::new())
    }

    /// The prototype of handles of `kind`, or `None` with an `Error` thrown
    /// when the row makes none, which a value of a row whose methods go on
    /// `kind` never meets.
    pub fn of(
        &self,
        scope: &v8::PinScope<'s, '_>,
        kind: &HandleKind,
    ) -> Option<v8::Local<'s, v8::Object>> {
        let found = self.0.iter().find(|(held, _)| *held == kind);
        if found.is_none() {
            throw_error(scope, &no_prototype(kind));
        }
        found.map(|(_, prototype)| *prototype)
    }
}

/// What makes a value member: the callback `native_members!` wrote, given
/// the runtime's state, the scope, the prototypes the row's namespace is
/// being made with, and the holder it's made for, whose first step is the
/// check. `None` with an exception pending when a step failed.
pub type Maker = for<'s> fn(
    &OpState,
    &v8::PinScope<'s, '_>,
    &Prototypes<'s>,
    Holder,
) -> Option<v8::Local<'s, v8::Value>>;

/// What the host makes of a native member.
#[derive(Debug, Clone, Copy)]
pub enum Member {
    /// A function of its callback, of a `length`.
    Function {
        /// The function's `length`: how many arguments it declares.
        length: usize,
        /// Its callback, as V8 calls it: the one `native_members!` wrote,
        /// whose first step is the check.
        callback: fn() -> v8::FunctionCallback,
        /// Whether it's `async`: it returns a promise it settled, rejected
        /// with what it threw ([`settle`]), listed for the tests.
        #[cfg(test)]
        asynchronous: bool,
    },
    /// A value, made once with the namespace.
    Value {
        /// What it is, as declared, listed for the tests.
        #[cfg(test)]
        kind: ValueKind,
        /// Its maker, the one `native_members!` wrote, whose first step is
        /// the check.
        make: Maker,
    },
}

/// What a value member is, as its declaration says.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// Data: the script's arguments, the process's id, the runtime's
    /// version.
    Data,
    /// A handle of a kind of the row's, made of the prototype the
    /// namespace is being made with (`env`'s root), declared `handle
    /// KIND(prototype)`.
    Handle(&'static HandleKind),
    /// An error family's class, the host's (`error_class.rs`), declared
    /// `class FAMILY(family)`.
    Class,
}

/// A well-known symbol a member is keyed by in place of a name, declared
/// `fn [SYMBOL](..)`: the realm's own, which V8 gives the host, never a
/// global a program can replace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WellKnownSymbol {
    /// The name JS gives a method of this key, a member's name and its
    /// function's `name`.
    pub name: &'static str,
    /// Which symbol it is.
    which: WellKnown,
}

/// The well-known symbols a member can be keyed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WellKnown {
    /// `Symbol.asyncIterator`.
    AsyncIterator,
    /// `Symbol.asyncDispose`, which `rusty_v8` binds no getter for, so the
    /// run reads it as it starts, before any code of a program's runs
    /// ([`NativeNamespaces::new`]).
    AsyncDispose,
}

/// `Symbol.asyncIterator`, the key of an async iterable's method that
/// returns its iterator.
pub const ASYNC_ITERATOR: WellKnownSymbol = WellKnownSymbol {
    name: "[Symbol.asyncIterator]",
    which: WellKnown::AsyncIterator,
};

/// `Symbol.asyncDispose`, the key of an async disposable's method that
/// disposes of it, as `await using` calls it.
pub const ASYNC_DISPOSE: WellKnownSymbol = WellKnownSymbol {
    name: "[Symbol.asyncDispose]",
    which: WellKnown::AsyncDispose,
};

impl WellKnownSymbol {
    /// The symbol: as V8 holds it for the isolate, or, for one V8's API
    /// gives no getter for, as the run read it as it started
    /// ([`NativeNamespaces::new`]). `None` with an `Error` thrown when the
    /// run holds none.
    fn get<'s>(
        self,
        state: &OpState,
        scope: &v8::PinScope<'s, '_>,
    ) -> Option<v8::Local<'s, v8::Symbol>> {
        match self.which {
            WellKnown::AsyncIterator => Some(v8::Symbol::get_async_iterator(scope)),
            WellKnown::AsyncDispose => {
                let handed = state
                    .try_borrow::<NativeNamespaces>()
                    .and_then(|namespaces| {
                        namespaces
                            .async_dispose
                            .borrow()
                            .as_ref()
                            .map(|symbol| v8::Local::new(scope, symbol))
                    });
                if handed.is_none() {
                    throw_error(scope, NO_ASYNC_DISPOSE);
                }
                handed
            }
        }
    }
}

/// A native member, as [`NATIVE_MEMBERS`](super::NATIVE_MEMBERS) lists it.
#[derive(Debug, Clone, Copy)]
pub struct NativeMember {
    /// The builtin it's a member of, by its specifier in the builtin table.
    pub module: &'static str,
    /// Its name, the export's or the method's, and a function's `name`;
    /// for a member keyed by a well-known symbol, the name JS gives a
    /// method of that key (`[Symbol.asyncIterator]`).
    pub name: &'static str,
    /// The well-known symbol it's keyed by in place of its name, if any.
    pub symbol: Option<WellKnownSymbol>,
    /// Where it goes.
    pub place: Place,
    /// What the host makes of it.
    pub member: Member,
    /// Whether it's a method that binds its receiver, declared `on
    /// KIND(receiver)`: a kind none of whose members does is a record's, the
    /// holder's own, made with each namespace.
    pub receiver: bool,
    /// Whether it acts as its holder, declared `bound holder`: given the
    /// holder its function carries as data, or its value is made for,
    /// listed for the tests, which hold that only an export or a member of
    /// a holder's record declares it.
    #[cfg(test)]
    pub bound: bool,
    /// The error family it declares: the one whose error a function
    /// throws (`throws`), or the one an error row's class is (`class`).
    /// Its row hands the realm's `Error` over when any member declares one
    /// ([`hands_over_error`]).
    pub family: Option<&'static ErrorFamily>,
    /// The grant it requires, or none for a grant-free module's member: the
    /// one its callback or its maker checks, listed for the tests.
    #[cfg(test)]
    pub grant: Option<Capability>,
}

/// The arguments a member declares, as the values passed: `undefined` past
/// the last one passed, as V8 gives it, reading nothing.
pub fn arguments<'s, const N: usize>(
    args: &v8::FunctionCallbackArguments<'s>,
) -> [v8::Local<'s, v8::Value>; N] {
    std::array::from_fn(|index| args.get(i32::try_from(index).unwrap_or(i32::MAX)))
}

/// What a member's callback borrows the runtime's `OpState` from: the
/// state of the runtime whose isolate calls it, as an op's is.
pub fn op_state(isolate: &v8::Isolate) -> std::rc::Rc<RefCell<OpState>> {
    JsRuntime::op_state_from(isolate)
}

/// Declares native members, each a function the host makes of the
/// callback written here, or a value it makes with the namespace, whose
/// first step is the check of what it names, refusing before its body
/// runs, and lists them in `NATIVE_MEMBERS`, the table the host makes them
/// from.
///
/// A member written `fn name(state, granted: Grant; scope, args...) for
/// "specifier"` requires that grant ([`require`](super::grant::require)),
/// and its body is given the [`Granted`](super::grant::Granted) token; one
/// written `fn name(state; scope, args...) for "specifier"` is a grant-free
/// module's, and requires only an authority. After `for "specifier"`, a
/// method names the kind of handle whose prototype it goes on and binds its
/// receiver, `on KIND(receiver)`, or, for a kind whose one object is a
/// record of functions that take no receiver (`fs`'s root), names the kind
/// alone, `on KIND`, and a function of such a kind that acts as the holder
/// its record was made for binds it after, `bound holder`, the body given
/// the [`Holder`] its function carries; an export names nothing more but
/// `bound holder`, given the holder its namespace was made for. Each
/// argument is the JS value passed, as `v8::Local<'s, v8::Value>`, and the
/// member's `length` is how many it declares before any written in
/// brackets, `[name]`, which it reads all the same, as JS leaves a
/// defaulted parameter out of a function's `length`. A method keyed by a
/// well-known symbol writes the symbol's const in brackets in place of its
/// name, `fn [ASYNC_ITERATOR](..)`. The scope is
/// `&mut v8::PinScope<'s, '_>`. The body's value is the member's result,
/// an `Option<v8::Local<'s, v8::Value>>`, `None` leaving it `undefined`,
/// which is what a member with no result and one that threw return.
///
/// A member written `async name(..)`, as `fn` is written otherwise, returns
/// a promise the host makes and settles before it returns ([`settle`]):
/// rejected with what its check or its body threw, a refusal of its grant
/// included, so it never throws to its caller, as an `async` function of
/// the Node module's doesn't; else fulfilled with its body's value.
///
/// A member written `later name(..)` returns a promise the host settles in
/// a later turn: its body, after the same check, ends with
/// [`later::defer`](super::later::defer) or
/// [`later::defer_task`](super::later::defer_task), which make the promise
/// and hand its settler to the member's work, and its value is an
/// `Option<later::Deferred<'s>>`, the promise as made, `None` when it threw
/// before deferring, which rejects the promise it returns as an `async`
/// member's does ([`later::settle_later`](super::later::settle_later)). To
/// the table and its pins it's `async`: JS sees the same function.
///
/// A member written `value name(state[, granted: Grant]; scope) for
/// "specifier"` is an export the host makes once, with the namespace, after
/// the same check, or, written `on KIND`, a value of the record a kind
/// whose functions take no receiver makes: its body is the value, an
/// `Option<v8::Local<'s, v8::Value>>`, `None` only when it threw. The scope
/// is `&v8::PinScope<'s, '_>`, and one written `bound holder` after its
/// kind is given the [`Holder`] the namespace is made for. A value is data
/// unless it says what else it
/// is: a handle, `handle KIND(prototype)` after `for "specifier"`, its body
/// given the prototype of the row's handles of `KIND` the namespace is
/// being made with under `prototype`, to make the handle of; or an error
/// row's class, `class FAMILY(name)` below. The table lists what each value
/// is for the tests (`ValueKind`).
///
/// Last, before the body, a function that throws a host error declares its
/// family, `throws FAMILY(name)`, and an error row's class the family it
/// is, `class FAMILY(name)`, `FAMILY` an [`ErrorFamily`] const: the body is
/// handed the [`DeclaredFamily`](super::error_class::DeclaredFamily) under
/// `name`, the one thing that throws the family's error or makes its
/// class, so a member throws only what it declares, and the table lists
/// it, so the member's row hands the realm's `Error` over
/// ([`hands_over_error`]).
macro_rules! native_members {
    (
        @require $what:expr, $kind:literal, $state:ident, $scope:ident,
        $granted:ident: $grant:ty
    ) => {
        let $granted: $crate::host::grant::Granted<$grant> =
            match $crate::host::grant::require::<$grant>($state) {
                Ok(granted) => granted,
                Err(refused) => {
                    $crate::host::throw_error($scope, &refused.message(&$what, $kind));
                    return None;
                }
            };
    };
    (@require $what:expr, $kind:literal, $state:ident, $scope:ident) => {
        if let Err(refused) = $crate::host::grant::require_authority($state) {
            $crate::host::throw_error($scope, &refused.message(&$what, $kind));
            return None;
        }
    };
    (@grant $grant:ty) => {
        Some(<$grant as $crate::host::grant::Grant>::CAPABILITY)
    };
    (@grant) => {
        None
    };
    (@place) => {
        $crate::host::native::Place::Export
    };
    (@place $kind:ident) => {
        $crate::host::native::Place::Method(&$kind)
    };
    (@family) => {
        None
    };
    (@family $family:ident) => {
        Some(&$family)
    };
    (@declared $($family:ident($declared:ident))?) => {
        $(
            let $declared =
                $crate::host::error_class::DeclaredFamily::of_member_declaration(&$family);
        )?
    };
    (@holder $scope:ident, $args:ident) => {};
    (@holder $scope:ident, $args:ident $holder:ident) => {
        let $holder = $crate::host::native::holder_of($scope, $args)?;
    };
    (@value_holder $holder_arg:ident) => {
        let _ = $holder_arg;
    };
    (@value_holder $holder_arg:ident $holder:ident) => {
        let $holder = $holder_arg;
    };
    (@bound) => {
        false
    };
    (@bound $holder:ident) => {
        true
    };
    (@binds_receiver) => {
        false
    };
    (@binds_receiver $kind:ident) => {
        false
    };
    (@binds_receiver $kind:ident $receiver:ident) => {
        true
    };
    (@receiver $args:ident) => {};
    (@receiver $args:ident $receiver:ident) => {
        let $receiver = deno_core::v8::Local::<deno_core::v8::Value>::from($args.this());
    };
    (@prototype $scope:ident, $prototypes:ident) => {
        let _ = $prototypes;
    };
    (@prototype $scope:ident, $prototypes:ident $handle:ident($prototype:ident)) => {
        let $prototype = $prototypes.of($scope, &$handle)?;
    };
    (@value_kind [] []) => {
        $crate::host::native::ValueKind::Data
    };
    (@value_kind [$handle:ident] []) => {
        $crate::host::native::ValueKind::Handle(&$handle)
    };
    (@value_kind [] [$class:ident]) => {
        $crate::host::native::ValueKind::Class
    };
    (@name $name:ident) => {
        stringify!($name)
    };
    (@name [$symbol:ident]) => {
        $symbol.name
    };
    (@symbol $name:ident) => {
        None
    };
    (@symbol [$symbol:ident]) => {
        Some($symbol)
    };
    (@result later) => {
        Option<$crate::host::later::Deferred<'s>>
    };
    (@result $what:ident) => {
        Option<deno_core::v8::Local<'s, deno_core::v8::Value>>
    };
    (
        @body $what:ident $name:expr, $module:literal, $state:ident,
        [$($granted:ident: $grant:ty)?], $scope:ident, [$($arg:ident)*],
        [$($receiver:ident)?], [$($holder:ident)?], [$($family:ident($declared:ident))?],
        $body:block
    ) => {{
        fn body<'s>(
            $scope: &mut deno_core::v8::PinScope<'s, '_>,
            args: &deno_core::v8::FunctionCallbackArguments<'s>,
        ) -> native_members!(@result $what) {
            let state = $crate::host::native::op_state($scope);
            let Ok(state) = state.try_borrow() else {
                $crate::host::throw_error($scope, $crate::host::native::STATE_BUSY);
                return None;
            };
            let $state: &deno_core::OpState = &state;
            native_members!(
                @require
                format!("{} of {}", $name, $module),
                "host function",
                $state,
                $scope
                $(, $granted: $grant)?
            );
            native_members!(@receiver args $($receiver)?);
            native_members!(@holder $scope, args $($holder)?);
            native_members!(@declared $($family($declared))?);
            let [$($arg),*] = $crate::host::native::arguments(args);
            $body
        }
        body
    }};
    (
        @member fn [$($doc:literal)*] $name:expr, $module:literal, $state:ident,
        [$($granted:ident: $grant:ty)?], $scope:ident, [$($arg:ident)*], [$($optional:ident)*],
        [$($kind:ident $(($receiver:ident))?)?], [$($holder:ident)?], [],
        [$($family:ident($declared:ident))?], [], $body:block
    ) => {
        $crate::host::native::Member::Function {
            length: <[&str]>::len(&[$(stringify!($arg)),*]),
            #[cfg(test)]
            asynchronous: false,
            callback: || {
                $(#[doc = $doc])*
                fn callback<'s>(
                    scope: &mut deno_core::v8::PinScope<'s, '_>,
                    args: deno_core::v8::FunctionCallbackArguments<'s>,
                    mut result: deno_core::v8::ReturnValue<'s, deno_core::v8::Value>,
                ) {
                    let body = native_members!(
                        @body fn $name, $module, $state, [$($granted: $grant)?], $scope,
                        [$($arg)* $($optional)*], [$($($receiver)?)?], [$($holder)?],
                        [$($family($declared))?], $body
                    );
                    if let Some(value) = body(scope, &args) {
                        result.set(value);
                    }
                }
                deno_core::v8::MapFnTo::map_fn_to(callback)
            },
        }
    };
    (
        @member async [$($doc:literal)*] $name:expr, $module:literal, $state:ident,
        [$($granted:ident: $grant:ty)?], $scope:ident, [$($arg:ident)*], [$($optional:ident)*],
        [$($kind:ident $(($receiver:ident))?)?], [$($holder:ident)?], [],
        [$($family:ident($declared:ident))?], [], $body:block
    ) => {
        $crate::host::native::Member::Function {
            length: <[&str]>::len(&[$(stringify!($arg)),*]),
            #[cfg(test)]
            asynchronous: true,
            callback: || {
                $(#[doc = $doc])*
                fn callback<'s>(
                    scope: &mut deno_core::v8::PinScope<'s, '_>,
                    args: deno_core::v8::FunctionCallbackArguments<'s>,
                    mut result: deno_core::v8::ReturnValue<'s, deno_core::v8::Value>,
                ) {
                    let body = native_members!(
                        @body async $name, $module, $state, [$($granted: $grant)?], $scope,
                        [$($arg)* $($optional)*], [$($($receiver)?)?], [$($holder)?],
                        [$($family($declared))?], $body
                    );
                    if let Some(promise) = $crate::host::native::settle(scope, |scope| body(scope, &args)) {
                        result.set(promise.into());
                    }
                }
                deno_core::v8::MapFnTo::map_fn_to(callback)
            },
        }
    };
    (
        @member later [$($doc:literal)*] $name:expr, $module:literal, $state:ident,
        [$($granted:ident: $grant:ty)?], $scope:ident, [$($arg:ident)*], [$($optional:ident)*],
        [$($kind:ident $(($receiver:ident))?)?], [$($holder:ident)?], [],
        [$($family:ident($declared:ident))?], [], $body:block
    ) => {
        $crate::host::native::Member::Function {
            length: <[&str]>::len(&[$(stringify!($arg)),*]),
            #[cfg(test)]
            asynchronous: true,
            callback: || {
                $(#[doc = $doc])*
                fn callback<'s>(
                    scope: &mut deno_core::v8::PinScope<'s, '_>,
                    args: deno_core::v8::FunctionCallbackArguments<'s>,
                    mut result: deno_core::v8::ReturnValue<'s, deno_core::v8::Value>,
                ) {
                    let body = native_members!(
                        @body later $name, $module, $state, [$($granted: $grant)?], $scope,
                        [$($arg)* $($optional)*], [$($($receiver)?)?], [$($holder)?],
                        [$($family($declared))?], $body
                    );
                    if let Some(promise) =
                        $crate::host::later::settle_later(scope, |scope| body(scope, &args))
                    {
                        result.set(promise.into());
                    }
                }
                deno_core::v8::MapFnTo::map_fn_to(callback)
            },
        }
    };
    (
        @member value [$($doc:literal)*] $name:expr, $module:literal, $state:ident,
        [$($granted:ident: $grant:ty)?], $scope:ident, [], [], [$($kind:ident)?],
        [$($holder:ident)?], [$($handle:ident($prototype:ident))?], [],
        [$($family:ident($declared:ident))?], $body:block
    ) => {
        $crate::host::native::Member::Value {
            #[cfg(test)]
            kind: native_members!(@value_kind [$($handle)?] [$($family)?]),
            make: {
                $(#[doc = $doc])*
                fn make<'s>(
                    $state: &deno_core::OpState,
                    $scope: &deno_core::v8::PinScope<'s, '_>,
                    prototypes: &$crate::host::native::Prototypes<'s>,
                    holder: $crate::host::native::Holder,
                ) -> Option<deno_core::v8::Local<'s, deno_core::v8::Value>> {
                    native_members!(
                        @require
                        format!("{} of {}", $name, $module),
                        "host value",
                        $state,
                        $scope
                        $(, $granted: $grant)?
                    );
                    native_members!(@prototype $scope, prototypes $($handle($prototype))?);
                    native_members!(@value_holder holder $($holder)?);
                    native_members!(@declared $($family($declared))?);
                    $body
                }
                make
            },
        }
    };
    ($(
        $(#[doc = $doc:literal])*
        $what:ident $([$symbol:ident])? $($name:ident)? (
            $state:ident $(, $granted:ident: $grant:ty)?;
            $scope:ident $(, $arg:ident)* $(, [$optional:ident])*
        )
            for $module:literal
            $(on $kind:ident $(($receiver:ident))?)?
            $(bound $holder:ident)?
            $(handle $handle:ident($prototype:ident))?
            $(throws $thrown:ident($thrower:ident))?
            $(class $class:ident($classer:ident))?
            $body:block
    )*) => {
        /// Every native member, the table the host makes them from, in
        /// declaration order.
        pub const NATIVE_MEMBERS: &[$crate::host::native::NativeMember] = &[$(
            $crate::host::native::NativeMember {
                module: $module,
                name: native_members!(@name $($name)? $([$symbol])?),
                symbol: native_members!(@symbol $($name)? $([$symbol])?),
                place: native_members!(@place $($kind)?),
                member: native_members!(
                    @member $what [$($doc)*] native_members!(@name $($name)? $([$symbol])?),
                    $module, $state, [$($granted: $grant)?], $scope, [$($arg)*],
                    [$($optional)*],
                    [$($kind $(($receiver))?)?], [$($holder)?], [$($handle($prototype))?],
                    [$($thrown($thrower))?], [$($class($classer))?], $body
                ),
                receiver: native_members!(@binds_receiver $($kind $($receiver)?)?),
                #[cfg(test)]
                bound: native_members!(@bound $($holder)?),
                family: native_members!(@family $($thrown)? $($class)?),
                #[cfg(test)]
                grant: native_members!(@grant $($grant)?),
            }
        ),*];
    };
}
pub(crate) use native_members;

/// Whether the row `specifier` hands the realm's `Error` over to the
/// namespace op: whether a member of it declares an error family, a
/// function that throws one or the error row's class, as the table lists
/// it. The row's backing script is made to hand it over then, and the op
/// refuses an `Error` from any other row.
pub fn hands_over_error(specifier: &str) -> bool {
    super::NATIVE_MEMBERS
        .iter()
        .any(|member| member.module == specifier && member.family.is_some())
}

/// The namespaces the run's native rows have made, put in its `OpState`
/// when it starts, empty: a row's prototypes and a holder's namespace join
/// once the namespace is whole.
#[derive(Default)]
pub struct NativeNamespaces {
    /// The rows made, each with the prototypes its holders share.
    rows: RefCell<Vec<Row>>,
    /// The namespaces made, one a row and holder, each held whole.
    namespaces: RefCell<Vec<Kept>>,
    /// `Symbol.asyncDispose`, as the run read it as it started, which the
    /// members keyed by it are made with.
    async_dispose: RefCell<Option<v8::Global<v8::Symbol>>>,
}

impl NativeNamespaces {
    /// None made yet, holding `Symbol.asyncDispose` as `runtime`'s realm
    /// holds it now, read from the global `Symbol` before any code of a
    /// program's runs, since V8's API gives no getter for it and a program
    /// can replace the global; none when the realm has no such symbol. The
    /// realm installs it once its context is made, past the snapshot, so
    /// `primordials` holds none to hand over. Two property reads a start.
    pub fn new(runtime: &mut JsRuntime) -> Self {
        deno_core::scope!(scope, runtime);
        let global = scope.get_current_context().global(scope);
        let symbol = name(scope, "Symbol")
            .and_then(|key| global.get(scope, key.into()))
            .and_then(|symbol| v8::Local::<v8::Object>::try_from(symbol).ok())
            .and_then(|symbol| {
                name(scope, "asyncDispose").and_then(|key| symbol.get(scope, key.into()))
            })
            .and_then(|symbol| v8::Local::<v8::Symbol>::try_from(symbol).ok())
            .map(|symbol| v8::Global::new(scope, symbol));
        Self {
            rows: RefCell::default(),
            namespaces: RefCell::default(),
            async_dispose: RefCell::new(symbol),
        }
    }
}

/// A row's handles' prototypes, made with its first namespace and shared by
/// every holder's: each kind's but a record's, which is its holder's.
struct Row {
    /// The row's specifier.
    module: &'static str,
    /// The prototype of each kind of handle it makes.
    prototypes: Vec<(&'static HandleKind, v8::Global<v8::Object>)>,
}

/// A row's namespace for one holder, as the run keeps it.
struct Kept {
    /// The row's specifier.
    module: &'static str,
    /// Whom it's for.
    holder: Holder,
    /// The namespace.
    namespace: v8::Global<v8::Object>,
}

impl NativeNamespaces {
    /// How many namespaces the run has made, each row's and holder's.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.namespaces.borrow().len()
    }
}

/// The namespace of the row and holder whose backing script asks: the one
/// the run holds, or one made now, then held, once the row's grant is
/// checked and what the script hands over is: `error`, the realm's `Error`,
/// from a row whose members declare an error family alone
/// ([`hands_over_error`]), which the run holds, checked when a class is
/// first made of it ([`ErrorClasses::hand_over`]), and `undefined` from every
/// other row. A holder's namespace after the row's first is made over the
/// prototypes the row holds. `None` with an exception pending when a step
/// failed: a `TypeError` for a caller that is no row's backing script nor
/// an instance's, `not_granted` for a row whose grant the run doesn't hold,
/// and an `Error` from a row that hands over none.
pub fn namespace<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    error: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, v8::Object>> {
    let Some((builtin, holder)) = calling_row(state, scope) else {
        throw_type_error(scope, NOT_A_ROW);
        return None;
    };
    if let Err(refused) = require_grant(state, builtin.grant) {
        throw_error(scope, &refused.message("op_gro_namespace", "host op"));
        return None;
    }
    let module = builtin.specifier;
    if hands_over_error(module) {
        let Some(classes) = state.try_borrow::<ErrorClasses>() else {
            throw_error(scope, NO_ERROR_CLASSES);
            return None;
        };
        classes.hand_over(scope, error);
    } else if !error.is_undefined() {
        throw_type_error(scope, NOT_HANDED);
        return None;
    }
    let Some(namespaces) = state.try_borrow::<NativeNamespaces>() else {
        throw_error(scope, NO_NAMESPACES);
        return None;
    };
    let held = namespaces
        .namespaces
        .borrow()
        .iter()
        .find(|made| made.module == module && made.holder == holder)
        .map(|made| v8::Local::new(scope, &made.namespace));
    if held.is_some() {
        return held;
    }
    let shared: Option<Vec<(&'static HandleKind, v8::Local<'s, v8::Object>)>> = namespaces
        .rows
        .borrow()
        .iter()
        .find(|row| row.module == module)
        .map(|row| {
            row.prototypes
                .iter()
                .map(|(kind, prototype)| (*kind, v8::Local::new(scope, prototype)))
                .collect()
        });
    let made = make(
        state,
        scope,
        module,
        super::NATIVE_MEMBERS,
        holder,
        shared.as_deref(),
    )?;
    if shared.is_none() {
        namespaces.rows.borrow_mut().push(Row {
            module,
            prototypes: made
                .shared
                .iter()
                .map(|(kind, prototype)| (*kind, v8::Global::new(scope, *prototype)))
                .collect(),
        });
    }
    namespaces.namespaces.borrow_mut().push(Kept {
        module,
        holder,
        namespace: v8::Global::new(scope, made.namespace),
    });
    Some(made.namespace)
}

/// The row whose backing script called the op, and the holder the
/// namespace is for: the one whose script the frame on top of the stack
/// runs, by the name `deno_core` compiled it under, the row's backing
/// specifier from the table ([`BACKING_SPECIFIERS`]), the project's, or an
/// instance's from the run's table of instances (`bootstrap.rs`'s
/// `Instances`), a package's, each matched whole, never a name the script
/// gives nor one taken apart, so no row's script can ask for another row's
/// namespace, nor a holder's for another's. `None` for any other caller.
fn calling_row(
    state: &OpState,
    scope: &v8::PinScope<'_, '_>,
) -> Option<(&'static Builtin, Holder)> {
    let trace = v8::StackTrace::current_stack_trace(scope, 1)?;
    let frame = trace.get_frame(scope, 0)?;
    let script = frame.get_script_name(scope)?.to_rust_string_lossy(scope);
    let row = |backing: &str| {
        BUILTINS
            .iter()
            .zip(BACKING_SPECIFIERS)
            .find(|(_, held)| **held == backing)
            .map(|(builtin, _)| builtin)
    };
    if let Some(builtin) = row(&script) {
        return Some((builtin, Holder::PROJECT));
    }
    let instance = state.try_borrow::<Instances>()?.backed_by(&script)?;
    Some((row(instance.backing_row)?, instance.holder))
}

/// The prototype the run holds for handles of `kind`, made with its row's
/// first namespace, for a factory to make a handle of; `None` when the
/// row's namespace wasn't made, which only a factory reached some other way
/// than through the namespace meets, and for a record's kind, its holder's.
pub fn prototype<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    kind: &HandleKind,
) -> Option<v8::Local<'s, v8::Object>> {
    let namespaces = state.try_borrow::<NativeNamespaces>()?;
    let rows = namespaces.rows.borrow();
    rows.iter()
        .flat_map(|row| &row.prototypes)
        .find(|(held, _)| *held == kind)
        .map(|(_, prototype)| v8::Local::new(scope, prototype))
}

/// Whether `value` is the export `name` of `module`'s namespace as the run
/// holds it for the project, `false` when the run holds no such namespace:
/// read natively from the host's own frozen record, running no code of a
/// caller's. The export is compared, never returned, so no host code reaches
/// a row's value, a root handle among them, past the namespace op's check
/// of the row's grant.
pub fn is_held_export(
    state: &OpState,
    scope: &v8::PinScope<'_, '_>,
    module: &str,
    name: &str,
    value: v8::Local<'_, v8::Value>,
) -> bool {
    let Some(namespaces) = state.try_borrow::<NativeNamespaces>() else {
        return false;
    };
    let made = namespaces.namespaces.borrow();
    let Some(made) = made
        .iter()
        .find(|made| made.module == module && made.holder == Holder::PROJECT)
    else {
        return false;
    };
    let namespace = v8::Local::new(scope, &made.namespace);
    super::name(scope, name)
        .and_then(|key| namespace.get(scope, key.into()))
        .is_some_and(|export| export.strict_equals(value))
}

/// A namespace made for a holder, and the prototypes its row's holders
/// share, which the namespace op holds with the row's first.
struct Made<'s> {
    /// The namespace.
    namespace: v8::Local<'s, v8::Object>,
    /// Each kind's prototype but a record's.
    shared: Vec<(&'static HandleKind, v8::Local<'s, v8::Object>)>,
}

/// Whether the kind `kind` of `members`, one row's, is a record's, its
/// holder's own: no member on it binds a receiver.
fn is_holders(members: &[&NativeMember], kind: &'static HandleKind) -> bool {
    !members
        .iter()
        .any(|member| member.place == Place::Method(kind) && member.receiver)
}

/// `module`'s namespace for `holder`, made of `members`' rows for it, with
/// its handles' prototypes: each kind's in the order the members name the
/// kinds, taken from `shared` where the row's first namespace made them, but
/// a record's, made for `holder`, its functions carrying it as their data;
/// then the namespace, its values made with those prototypes and given
/// `holder`, and its functions carrying it. `None` with an exception pending
/// when a step failed.
fn make<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    module: &'static str,
    members: &[NativeMember],
    holder: Holder,
    shared: Option<&[(&'static HandleKind, v8::Local<'s, v8::Object>)]>,
) -> Option<Made<'s>> {
    let members: Vec<&NativeMember> = members
        .iter()
        .filter(|member| member.module == module)
        .collect();
    let kinds = kinds_in_order(&members);
    let mut prototypes = Prototypes(Vec::with_capacity(kinds.len()));
    let mut kept = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let holders = is_holders(&members, kind);
        let held = shared
            .filter(|_| !holders)
            .and_then(|shared| shared.iter().find(|(held, _)| *held == kind))
            .map(|(_, prototype)| *prototype);
        let prototype = if let Some(prototype) = held {
            prototype
        } else {
            let methods = members
                .iter()
                .filter(|member| member.place == Place::Method(kind));
            let parent = match kind.parent {
                Some(parent) => Some(prototypes.of(scope, parent)?),
                None => None,
            };
            let data = holders.then_some(holder);
            record(
                state,
                scope,
                methods,
                &prototypes,
                parent,
                None,
                holder,
                data,
            )?
        };
        if !holders {
            kept.push((kind, prototype));
        }
        prototypes.0.push((kind, prototype));
    }
    let exports = members
        .iter()
        .filter(|member| member.place == Place::Export);
    let namespace = record(
        state,
        scope,
        exports,
        &prototypes,
        None,
        Some("default"),
        holder,
        Some(holder),
    )?;
    Some(Made {
        namespace,
        shared: kept,
    })
}

/// The kinds of handle `members` put methods on, with each kind they
/// extend, in the order their prototypes are made: a kind after the one it
/// extends, and a kind whose record holds a value after every kind whose
/// record holds none, so the value can be a handle of any of those (`fs`'s
/// `project`, an `FsDir`, on its root's record); otherwise in the order the
/// members first name them.
fn kinds_in_order(members: &[&NativeMember]) -> Vec<&'static HandleKind> {
    let mut named: Vec<&'static HandleKind> = Vec::new();
    for member in members {
        if let Place::Method(kind) = member.place {
            let mut lineage: Vec<&'static HandleKind> = kind.lineage().collect();
            lineage.reverse();
            for kind in lineage {
                if !named.contains(&kind) {
                    named.push(kind);
                }
            }
        }
    }
    let holds_a_value = |kind: &HandleKind| {
        members.iter().any(|member| {
            matches!(member.place, Place::Method(placed) if placed == kind)
                && matches!(member.member, Member::Value { .. })
        })
    };
    let (mut ordered, valued): (Vec<_>, Vec<_>) =
        named.into_iter().partition(|kind| !holds_a_value(kind));
    ordered.extend(valued);
    ordered
}

/// A frozen record of each of `members`, under its name, a function, given
/// `data` as its holder when it's a record's or a namespace's, or the value
/// its maker makes with `prototypes` for `holder`, and `undefined` under
/// `undefined_at` when given, whose prototype is `prototype`, or `null`.
#[expect(
    clippy::too_many_arguments,
    reason = "each is one part of the record, and a struct of them would be built at one call"
)]
fn record<'s, 'm>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    members: impl Iterator<Item = &'m &'m NativeMember>,
    prototypes: &Prototypes<'s>,
    prototype: Option<v8::Local<'s, v8::Object>>,
    undefined_at: Option<&str>,
    holder: Holder,
    data: Option<Holder>,
) -> Option<v8::Local<'s, v8::Object>> {
    let mut names: Vec<v8::Local<'s, v8::Name>> = Vec::new();
    let mut values: Vec<v8::Local<'s, v8::Value>> = Vec::new();
    for member in members {
        names.push(match member.symbol {
            Some(symbol) => symbol.get(state, scope)?.into(),
            None => name(scope, member.name)?,
        });
        values.push(match member.member {
            Member::Function {
                length, callback, ..
            } => function(scope, member.name, length, callback, data)?.into(),
            Member::Value { make, .. } => make(state, scope, prototypes, holder)?,
        });
    }
    if let Some(key) = undefined_at {
        names.push(name(scope, key)?);
        values.push(v8::undefined(scope).into());
    }
    let prototype = prototype.map_or_else(|| v8::null(scope).into(), Into::into);
    let record = v8::Object::with_prototype_and_properties(scope, prototype, &names, &values);
    record.set_integrity_level(scope, v8::IntegrityLevel::Frozen)?;
    Some(record)
}

/// The promise an `async` member returns: made by the host, and settled
/// before it's returned, rejected with what `run`, the member's check and
/// body, threw, else fulfilled with what it returned, `undefined` for
/// nothing. A call V8 terminated keeps its termination and returns no
/// promise. Nothing settled reads a property but V8's own lookup of a
/// fulfilled value's `then`, which a record or handle of the host's answers
/// from itself or a null prototype, and a `Uint8Array` (`fs`'s reads)
/// through the realm's prototypes, as any promise fulfilled with one does.
pub fn settle<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    run: impl FnOnce(&mut v8::PinScope<'s, '_>) -> Option<v8::Local<'s, v8::Value>>,
) -> Option<v8::Local<'s, v8::Promise>> {
    v8::tc_scope!(let tc, scope);
    let value = run(tc);
    if tc.has_terminated() {
        tc.rethrow();
        return None;
    }
    let thrown = if tc.has_caught() {
        tc.exception()
    } else {
        None
    };
    tc.reset();
    let resolver = v8::PromiseResolver::new(tc)?;
    if let Some(thrown) = thrown {
        resolver.reject(tc, thrown)?;
    } else {
        let value = value.unwrap_or_else(|| v8::undefined(tc).into());
        resolver.resolve(tc, value)?;
    }
    Some(resolver.get_promise(tc))
}

/// The function of a member named `name`: `callback`, named, of `length`,
/// carrying `holder` as its data when given, not a constructor, so it has
/// no `prototype`, and frozen. `None` with an exception pending when V8
/// failed.
fn function<'s>(
    scope: &v8::PinScope<'s, '_>,
    name: &str,
    length: usize,
    callback: fn() -> v8::FunctionCallback,
    holder: Option<Holder>,
) -> Option<v8::Local<'s, v8::Function>> {
    let builder = v8::Function::builder_raw(callback());
    let builder = match holder {
        Some(holder) => builder.data(v8::Integer::new_from_unsigned(scope, holder.number()).into()),
        None => builder,
    };
    let function = builder
        .length(i32::try_from(length).unwrap_or(i32::MAX))
        .constructor_behavior(v8::ConstructorBehavior::Throw)
        .build(scope)?;
    function.set_name(v8::String::new(scope, name)?);
    function.set_integrity_level(scope, v8::IntegrityLevel::Frozen)?;
    Some(function)
}

/// A function and a value of a row that needs a grant, for the tests of
/// the form's check and of a namespace made whole or not at all.
#[cfg(test)]
pub mod probe {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use deno_core::{OpState, v8};

    use crate::ArgsGrant;
    use crate::host::throw_error;

    /// How many times the probe's body ran, past its check, so a test
    /// sees a body that ran before a refusal.
    pub static RAN: AtomicUsize = AtomicUsize::new(0);

    /// How many times the probe value's maker ran, past its check.
    pub static MADE: AtomicUsize = AtomicUsize::new(0);

    /// Whether the probe value's maker fails, past its check.
    pub static FAIL: AtomicBool = AtomicBool::new(false);

    /// The probe value, as the host makes a namespace's value.
    pub fn value<'s>(
        state: &OpState,
        scope: &v8::PinScope<'s, '_>,
    ) -> Option<v8::Local<'s, v8::Value>> {
        let super::Member::Value { make, .. } = NATIVE_MEMBERS[1].member else {
            return None;
        };
        make(
            state,
            scope,
            &super::Prototypes::none(),
            super::Holder::PROJECT,
        )
    }

    /// The probe table's namespace, made as the namespace op makes a
    /// row's, whether it was made: not when a value's maker failed.
    pub fn namespace_made(state: &OpState, scope: &v8::PinScope<'_, '_>) -> bool {
        let module = NATIVE_MEMBERS[0].module;
        super::make(
            state,
            scope,
            module,
            NATIVE_MEMBERS,
            super::Holder::PROJECT,
            None,
        )
        .is_some()
    }

    /// The probe's function, as the host makes a member's.
    pub fn function<'s>(scope: &v8::PinScope<'s, '_>) -> Option<v8::Local<'s, v8::Function>> {
        function_of(scope, &NATIVE_MEMBERS[0])
    }

    /// `member`'s function, as the host makes a member's, for a test's
    /// own table; `None` for a value.
    pub fn function_of<'s>(
        scope: &v8::PinScope<'s, '_>,
        member: &super::NativeMember,
    ) -> Option<v8::Local<'s, v8::Function>> {
        let super::Member::Function {
            length, callback, ..
        } = member.member
        else {
            return None;
        };
        super::function(scope, member.name, length, callback, None)
    }

    /// A row of one export declared `bound holder`, for the test that an
    /// export acts as the holder its namespace was made for.
    pub mod bound {
        use deno_core::v8;

        native_members! {
            /// The number of the holder it acts as.
            fn holder_number(state; scope) for "@fuzdev/gro/args.ts" bound holder {
                Some(v8::Integer::new_from_unsigned(scope, holder.number()).into())
            }
        }
    }

    /// The number of the holder [`bound`]'s export acts as when called from
    /// a namespace made for `holder`, as the namespace op makes a row's;
    /// `None` with an exception pending when a step failed.
    pub fn bound_holder(
        state: &OpState,
        scope: &v8::PinScope<'_, '_>,
        holder: super::Holder,
    ) -> Option<u32> {
        let module = bound::NATIVE_MEMBERS[0].module;
        let made = super::make(state, scope, module, bound::NATIVE_MEMBERS, holder, None)?;
        let key = v8::String::new(scope, bound::NATIVE_MEMBERS[0].name)?;
        let function =
            v8::Local::<v8::Function>::try_from(made.namespace.get(scope, key.into())?).ok()?;
        let receiver = v8::undefined(scope).into();
        function.call(scope, receiver, &[])?.uint32_value(scope)
    }

    native_members! {
        /// Returns `"ran"`, once the check passed.
        fn probe(state, _granted: ArgsGrant; scope, value) for "@fuzdev/gro/args.ts" {
            let _ = value;
            RAN.fetch_add(1, Ordering::Relaxed);
            v8::String::new(scope, "ran").map(Into::into)
        }

        /// `"made"`, once the check passed, or an `Error` thrown when
        /// [`FAIL`] is set.
        value probe_value(state, _granted: ArgsGrant; scope) for "@fuzdev/gro/args.ts" {
            MADE.fetch_add(1, Ordering::Relaxed);
            if FAIL.load(Ordering::Relaxed) {
                throw_error(scope, "the probe value failed");
                return None;
            }
            v8::String::new(scope, "made").map(Into::into)
        }
    }
}

#[cfg(test)]
mod tests;
