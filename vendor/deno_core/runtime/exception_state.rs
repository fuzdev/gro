// Copyright 2018-2026 the Deno authors. MIT license.

use std::cell::Cell;
use std::cell::RefCell;
// gro patch: the pending rejections are kept by promise
use std::collections::HashMap;
use std::collections::VecDeque;

use crate::error::JsError;
use crate::error::exception_to_err_result;

#[derive(Default)]
pub(crate) struct ExceptionState {
  // TODO(nayeemrmn): This is polled in `exception_to_err_result()` which is
  // flimsy. Try to poll it similarly to `pending_promise_rejections`.
  dispatched_exception: Cell<Option<v8::Global<v8::Value>>>,
  dispatched_exception_is_promise: Cell<bool>,
  #[allow(clippy::type_complexity, reason = "complex type is necessary here")]
  // gro patch: kept by promise, each with its place in the order they came, so a handler added to one of many costs no walk of the rest
  pub(crate) pending_promise_rejections: RefCell<
    HashMap<
      v8::Global<v8::Promise>,
      (u64, v8::Global<v8::Value>, v8::Global<v8::Value>),
    >,
  >,
  // gro patch: the place the next pending rejection takes
  next_promise_rejection: Cell<u64>,
  pub(crate) pending_handled_promise_rejections:
    RefCell<VecDeque<(v8::Global<v8::Promise>, v8::Global<v8::Value>)>>,
  // gro patch: what each module evaluation that rejected threw, so its unhandled rejection is reported ahead of those its jobs made in the same batch
  pub(crate) module_evaluation_rejections: RefCell<Vec<v8::Global<v8::Value>>>,
  pub(crate) js_build_custom_error_cb:
    RefCell<Option<v8::Global<v8::Function>>>,
  /// Map of registered error class name to its constructor (the JS
  /// `Deno.core.errorConstructors` object). Used to natively rebuild an
  /// exception with the correct prototype without re-entering JS, e.g. from a
  /// V8 fast call. See [`crate::error::throw_js_error_class`].
  pub(crate) js_error_constructors: RefCell<Option<v8::Global<v8::Object>>>,
  pub(crate) js_handled_promise_rejection_cb:
    RefCell<Option<v8::Global<v8::Function>>>,
  pub(crate) js_format_exception_cb: RefCell<Option<v8::Global<v8::Function>>>,
}

impl ExceptionState {
  /// Clear all the associated v8 objects to prepare for this isolate to be torn down, either for
  /// a snapshot or for process termination purposes.
  ///
  /// The [`ExceptionState`] is not considered valid after this operation and should not be used.
  /// It generally will not live long after this, however.
  pub(crate) fn prepare_to_destroy(&self) {
    // TODO(mmastrac): we can probably move this to Drop eventually
    self.js_build_custom_error_cb.borrow_mut().take();
    self.js_error_constructors.borrow_mut().take();
    self.js_handled_promise_rejection_cb.borrow_mut().take();
    self.js_format_exception_cb.borrow_mut().take();
    self.pending_promise_rejections.borrow_mut().clear();
    // gro patch: the module evaluations' reasons are V8 handles too
    self.module_evaluation_rejections.borrow_mut().clear();
    self.dispatched_exception.set(None);
  }

  pub(crate) fn clear_error(&self) {
    self.dispatched_exception_is_promise.set(false);
    self.dispatched_exception.set(None);
  }

  pub(crate) fn has_dispatched_exception(&self) -> bool {
    // SAFETY: we limit access to this cell to this method only
    unsafe {
      self
        .dispatched_exception
        .as_ptr()
        .as_ref()
        .unwrap_unchecked()
        .is_some()
    }
  }

  pub(crate) fn set_dispatched_exception(
    &self,
    exception: v8::Global<v8::Value>,
    promise: bool,
  ) {
    // gro patch: the first exception dispatched stays the one reported, as Node's first uncaught error ends the process: a later one is dispatched only by code that ran after a stop V8 dropped or deno_core cancelled
    if self.has_dispatched_exception() {
      return;
    }
    self.dispatched_exception.set(Some(exception));
    self.dispatched_exception_is_promise.set(promise);
  }

  /// If there is an exception condition (ie: an unhandled promise rejection or exception, or
  /// the runtime is shut down), returns it from here. If not, returns `Ok`.
  pub(crate) fn check_exception_condition(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<(), Box<JsError>> {
    if self.has_dispatched_exception() {
      let undefined = v8::undefined(scope);
      exception_to_err_result(
        scope,
        undefined.into(),
        self.dispatched_exception_is_promise.get(),
        true,
      )
    } else {
      Ok(())
    }
  }

  pub(crate) fn is_dispatched_exception_promise(&self) -> bool {
    self.dispatched_exception_is_promise.get()
  }

  pub(crate) fn get_dispatched_exception_as_local<'s, 'i>(
    &self,
    scope: &mut v8::PinScope<'s, 'i>,
  ) -> Option<v8::Local<'s, v8::Value>> {
    // SAFETY: we limit access to this cell to this method only
    unsafe {
      self
        .dispatched_exception
        .as_ptr()
        .as_ref()
        .unwrap_unchecked()
    }
    .as_ref()
    .map(|global| v8::Local::new(scope, global))
  }

  // gro patch: the pending unhandled rejections, taken with each module evaluation's own rejection first, matched by its reason's identity (SameValue), so the module's throw is reported over the rejections its jobs made in the same drain, as Node reports it
  #[allow(clippy::type_complexity, reason = "complex type is necessary here")]
  pub(crate) fn take_pending_promise_rejections(
    &self,
    scope: &mut v8::PinScope,
  ) -> VecDeque<(
    v8::Global<v8::Promise>,
    v8::Global<v8::Value>,
    v8::Global<v8::Value>,
  )> {
    let mut rejections: Vec<_> =
      std::mem::take(&mut *self.pending_promise_rejections.borrow_mut())
        .into_iter()
        .collect();
    rejections.sort_unstable_by_key(|(_, (place, _, _))| *place);
    let rejections: VecDeque<_> = rejections
      .into_iter()
      .map(|(promise, (_, reason, context))| (promise, reason, context))
      .collect();
    let mut reasons = self.module_evaluation_rejections.borrow_mut();
    if reasons.is_empty() {
      return rejections;
    }
    let mut first = VecDeque::new();
    let mut rest = VecDeque::new();
    for rejection in rejections {
      let value = v8::Local::new(scope, &rejection.1);
      let found = reasons
        .iter()
        .position(|reason| v8::Local::new(scope, reason).same_value(value));
      if let Some(index) = found {
        reasons.remove(index);
        first.push_back(rejection);
      } else {
        rest.push_back(rejection);
      }
    }
    first.append(&mut rest);
    first
  }

  /// Tracks this promise rejection until we have a chance to give it to the unhandled promise rejection handler.
  /// This performs the role of `HostPromiseRejectionTracker` from https://262.ecma-international.org/14.0/#sec-host-promise-rejection-tracker.
  ///
  /// Notes from ECMAScript's `HostPromiseRejectionTracker` operation:
  ///
  /// - HostPromiseRejectionTracker is called with the operation argument set to "reject" when a promise is rejected
  ///   without any handlers, or "handle" when a handler is added to a previously rejected promise for the first time.
  /// - Host environments can use this operation to track promise rejections without causing abrupt completion.
  /// - Implementations may notify developers of unhandled rejections and invalidate notifications if new handlers are attached.
  /// - If operation is "handle", an implementation should not hold a reference to promise in a way that would
  ///   interfere with garbage collection.
  /// - An implementation may hold a reference to promise if operation is "reject", since it is expected that rejections
  ///   will be rare and not on hot code paths.
  pub fn track_promise_rejection<'s, 'i>(
    &self,
    scope: &mut v8::PinScope<'s, 'i>,
    promise: v8::Local<v8::Promise>,
    event: v8::PromiseRejectEvent,
    rejection_value: Option<v8::Local<v8::Value>>,
  ) {
    use v8::PromiseRejectEvent::*;
    let promise_global = v8::Global::new(scope, promise);
    match event {
      PromiseRejectWithNoHandler => {
        let error = rejection_value.unwrap();
        let error_global = v8::Global::new(scope, error);
        let async_context = scope.get_continuation_preserved_embedder_data();
        let async_context_global = v8::Global::new(scope, async_context);
        // gro patch: kept by promise, at the next place in the order
        let place = self.next_promise_rejection.get();
        self.next_promise_rejection.set(place + 1);
        self.pending_promise_rejections.borrow_mut().insert(
          promise_global,
          (place, error_global, async_context_global),
        );
      }
      PromiseHandlerAddedAfterReject => {
        // The code has until the event loop yields to attach a handler and avoid an unhandled rejection
        // event. If we haven't delivered an unhandled exception event yet, we search for the old promise
        // in this list and remove it. If it doesn't exist, that means it was already "handled as unhandled"
        // and we need to fire a rejectionhandled event.
        let mut rejections = self.pending_promise_rejections.borrow_mut();
        // gro patch: found by promise, without a walk of the others
        if rejections.remove(&promise_global).is_none() {
          // Don't hold the lock while we go back into v8
          drop(rejections);
          // The unhandled rejection was already delivered, so this means we need to deliver a
          // "rejectionhandled" event if anyone cares.
          if self.js_handled_promise_rejection_cb.borrow().is_some() {
            let error = promise.result(scope);
            let error_global = v8::Global::new(scope, error);
            self
              .pending_handled_promise_rejections
              .borrow_mut()
              .push_back((promise_global, error_global));
          }
        }
      }
      PromiseRejectAfterResolved => {}
      PromiseResolveAfterResolved => {
        // Should not warn. See #1272
      }
    }
  }
}
