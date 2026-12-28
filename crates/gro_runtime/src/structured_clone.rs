//! `structuredClone`'s native half: one call that writes a value with V8's
//! serializer and reads the copy back, for the bootstrap's `structuredClone`,
//! `performance`'s `detail`, and the chunks of a cloned `Request`'s or
//! `Response`'s body.
//!
//! V8's format holds plain data. What it can't hold, a buffer the caller
//! moves, a `SharedArrayBuffer`, a `WebAssembly.Module`, a copy of an object
//! of the platform's, stands in the bytes as its index in a list of that
//! kind ([`Carried`]). The lists are the call's own, so a clone that fails
//! at any step drops all it took, and no index means anything in another
//! call.
//!
//! JS runs only while the value is written: its own getters, and the script's
//! `copy_ours`, which makes the copy of a `Blob`, a `File`, or a
//! `DOMException` there and refuses what the platform says has no clone. A
//! copy is whole then, unless a program made an exception's `stack` something
//! other than a string. Such a stack is written after the value, by the same
//! serializer, as Node writes it, so an object in both is one object in the
//! clone and a stack can hold its own exception. V8 allows no JS while it
//! reads, and none is needed: a copy is handed over as it is, and a stack
//! defined on its own. So nothing runs between the first byte read and the
//! return, and the buffers the caller moves are detached last: each one's
//! memory is in the clone and still in the caller's buffer for that stretch,
//! which nobody can see, and a clone that fails to read, for want of stack or
//! memory, leaves the caller's buffers as they were.
//!
//! It carries no authority and protects nothing: a clone is made of what its
//! caller holds. Which object may be the platform's is told by the own
//! property each of `deno_web`'s that is copied or refused has under
//! `deno_webidl`'s brand (an event has none, and clones as plain data), a
//! symbol a program can read off any of them and put on its own object, or,
//! for gro's `FormData`, `Headers`, `Request`, and `Response`, which have no such
//! property, by their prototypes. Either way it asks `copy_ours` about that
//! object and no more, and never about one whose prototype is
//! `Object.prototype`, no class's. Neither test runs a proxy's trap.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gro_v8::PendingArrayBuffer;
use v8::{
    ValueDeserializerHelper as _, ValueDeserializerImpl, ValueSerializerHelper as _,
    ValueSerializerImpl,
};

use crate::bootstrap::functions::passed;
use crate::host::throw_range_error;

/// Node's message for a buffer that can't be moved.
const UNTRANSFERABLE: &str = "Cannot transfer object of unsupported type.";

/// V8's message for a detached buffer in the value.
const DETACHED: &str = "An ArrayBuffer is detached and could not be cloned.";

/// V8's message for a clone it has no memory to write.
const UNALLOCATED: &str = "Data cannot be cloned, out of memory.";

/// What a clone that ends with neither a value nor an error of V8's is
/// thrown as, a `RangeError`: none is known to.
const UNCLONED: &str = "could not deserialize value";

/// What the bytes hold by index, the moved buffers aside.
#[derive(Default)]
struct Carried {
    /// The memory of each `SharedArrayBuffer`.
    shared: RefCell<Vec<v8::SharedRef<v8::BackingStore>>>,
    /// Each `WebAssembly.Module`'s compiled code.
    modules: RefCell<Vec<v8::CompiledWasmModule>>,
    /// The copies `copy_ours` made.
    copies: RefCell<Vec<v8::Global<v8::Object>>>,
    /// The stacks of the exceptions among them that aren't strings, which
    /// follow the value in the bytes, in this order.
    stacks: RefCell<Vec<Stack>>,
}

/// A `DOMException`'s stack that isn't a string.
struct Stack {
    /// The exception's copy, whose `stack` the clone of `value` becomes.
    copy: v8::Global<v8::Object>,
    /// The caller's own.
    value: v8::Global<v8::Value>,
}

/// `item` added to `list`, by its index, or `None` when there's no memory
/// for it.
fn carry<T>(list: &RefCell<Vec<T>>, item: T) -> Option<u32> {
    let mut list = list.borrow_mut();
    let index = u32::try_from(list.len()).ok()?;
    list.try_reserve(1).ok()?;
    list.push(item);
    Some(index)
}

/// Throws the `DataCloneError` that `refusal`, the script's, makes of
/// `message`, or what making it threw.
fn throw_refusal<'s>(
    scope: &v8::PinScope<'s, '_>,
    refusal: v8::Local<'_, v8::Function>,
    message: v8::Local<'s, v8::String>,
) {
    let undefined = v8::undefined(scope).into();
    if let Some(error) = refusal.call(scope, undefined, &[message.into()]) {
        scope.throw_exception(error);
    }
}

/// [`throw_refusal`] of a message of gro's.
fn throw_refusal_of(
    scope: &v8::PinScope<'_, '_>,
    refusal: v8::Local<'_, v8::Function>,
    message: &str,
) {
    if let Some(message) = v8::String::new(scope, message) {
        throw_refusal(scope, refusal, message);
    }
}

/// What V8's serializer asks while it writes a value.
struct Writer<'a> {
    lists: Rc<Carried>,
    brand: v8::Local<'a, v8::Name>,
    unbranded: Vec<v8::Local<'a, v8::Value>>,
    /// `Object.prototype`, whose own prototype is `null` for good.
    plain: Option<v8::Local<'a, v8::Value>>,
    copy_ours: v8::Local<'a, v8::Function>,
    refusal: v8::Local<'a, v8::Function>,
    /// The index of the copy `is_host_object` had made, for the write of the
    /// same object, which V8 asks for next.
    copied: Cell<Option<u32>>,
}

impl Writer<'_> {
    /// `index`, or `None` with V8's refusal of a clone it has no memory for
    /// thrown: V8 takes no index with no error for a value it can't write.
    fn carried(&self, scope: &v8::PinScope<'_, '_>, index: Option<u32>) -> Option<u32> {
        if index.is_none() {
            throw_refusal_of(scope, self.refusal, UNALLOCATED);
        }
        index
    }

    /// Whether one of `unbranded` is `prototype` or on its own chain, as far
    /// as a proxy on it, whose prototype V8 gives as `null` with no trap run,
    /// or `Object.prototype`, past which there is nothing.
    fn is_unbranded<'s>(
        &self,
        scope: &v8::PinScope<'s, '_>,
        mut prototype: v8::Local<'s, v8::Value>,
    ) -> bool {
        while Some(prototype) != self.plain {
            if self.unbranded.contains(&prototype) {
                return true;
            }
            let Some(next) = v8::Local::<v8::Object>::try_from(prototype)
                .ok()
                .and_then(|object| object.get_prototype(scope))
            else {
                return false;
            };
            prototype = next;
        }
        false
    }

    /// The index of the copy in what `copy_ours` returned, or `None` with an
    /// error thrown: the copy, or an array of it and a stack that isn't a
    /// string.
    fn carried_copy<'s>(
        &self,
        scope: &v8::PinScope<'s, '_>,
        mut copy: v8::Local<'s, v8::Object>,
    ) -> Option<u32> {
        if let Ok(pair) = v8::Local::<v8::Array>::try_from(copy) {
            copy = pair.get_index(scope, 0)?.try_into().ok()?;
            let stack = Stack {
                copy: v8::Global::new(scope, copy),
                value: v8::Global::new(scope, pair.get_index(scope, 1)?),
            };
            let index = carry(&self.lists.stacks, stack);
            self.carried(scope, index)?;
        }
        let index = carry(&self.lists.copies, v8::Global::new(scope, copy));
        self.carried(scope, index)
    }
}

impl ValueSerializerImpl for Writer<'_> {
    fn throw_data_clone_error<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        message: v8::Local<'s, v8::String>,
    ) {
        throw_refusal(scope, self.refusal, message);
    }

    fn has_custom_host_object(&self, _isolate: &v8::Isolate) -> bool {
        true
    }

    /// Whether `object` is written as a copy `copy_ours` made, which is made
    /// here: an object with `Object.prototype` for a prototype, or with no
    /// brand of its own and no prototype of `unbranded`'s, is plain data, and
    /// so is one `copy_ours` returns nothing for.
    fn is_host_object<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        object: v8::Local<'s, v8::Object>,
    ) -> Option<bool> {
        let prototype = object.get_prototype(scope)?;
        if Some(prototype) == self.plain
            || !object.has_own_property(scope, self.brand)?
                && (self.unbranded.is_empty() || !self.is_unbranded(scope, prototype))
        {
            return Some(false);
        }
        let undefined = v8::undefined(scope).into();
        let copy = self.copy_ours.call(scope, undefined, &[object.into()])?;
        let Ok(copy) = v8::Local::<v8::Object>::try_from(copy) else {
            return Some(false);
        };
        self.copied.set(Some(self.carried_copy(scope, copy)?));
        Some(true)
    }

    fn write_host_object<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        _object: v8::Local<'s, v8::Object>,
        serializer: &dyn v8::ValueSerializerHelper,
    ) -> Option<bool> {
        // V8 asks for an object with an interceptor without asking
        // `is_host_object`; a program is handed none
        let Some(index) = self.copied.take() else {
            throw_refusal_of(scope, self.refusal, "Unsupported object type");
            return None;
        };
        serializer.write_uint32(index);
        Some(true)
    }

    fn get_shared_array_buffer_id<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        buffer: v8::Local<'s, v8::SharedArrayBuffer>,
    ) -> Option<u32> {
        let index = carry(&self.lists.shared, buffer.get_backing_store());
        self.carried(scope, index)
    }

    fn get_wasm_module_transfer_id(
        &self,
        scope: &mut v8::PinScope<'_, '_>,
        module: v8::Local<'_, v8::WasmModuleObject>,
    ) -> Option<u32> {
        let index = carry(&self.lists.modules, module.get_compiled_module());
        self.carried(scope, index)
    }
}

/// What V8's deserializer asks while it reads the copy. An index is always
/// one [`Writer`] wrote, so each of these finds what it names.
struct Reader(Rc<Carried>);

impl ValueDeserializerImpl for Reader {
    fn read_host_object<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        deserializer: &dyn v8::ValueDeserializerHelper,
    ) -> Option<v8::Local<'s, v8::Object>> {
        let mut index = 0;
        if !deserializer.read_uint32(&mut index) {
            return None;
        }
        let copies = self.0.copies.borrow();
        let copy = copies.get(usize::try_from(index).ok()?)?;
        Some(v8::Local::new(scope, copy))
    }

    fn get_shared_array_buffer_from_id<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        index: u32,
    ) -> Option<v8::Local<'s, v8::SharedArrayBuffer>> {
        let shared = self.0.shared.borrow();
        let memory = shared.get(usize::try_from(index).ok()?)?;
        Some(v8::SharedArrayBuffer::with_backing_store(scope, memory))
    }

    fn get_wasm_module_from_id<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        index: u32,
    ) -> Option<v8::Local<'s, v8::WasmModuleObject>> {
        let modules = self.0.modules.borrow();
        let module = modules.get(usize::try_from(index).ok()?)?;
        v8::WasmModuleObject::from_compiled_module(scope, module)
    }
}

/// The buffers `transfer` lists, or `None` with the refusal of the first V8
/// can't detach, a `WebAssembly.Memory`'s, thrown.
fn transferred<'s>(
    scope: &v8::PinScope<'s, '_>,
    transfer: Option<v8::Local<'s, v8::Array>>,
    refusal: v8::Local<'s, v8::Function>,
) -> Option<Vec<v8::Local<'s, v8::ArrayBuffer>>> {
    let Some(transfer) = transfer else {
        return Some(Vec::new());
    };
    let mut buffers = Vec::new();
    if buffers
        .try_reserve_exact(usize::try_from(transfer.length()).ok()?)
        .is_err()
    {
        throw_refusal_of(scope, refusal, UNALLOCATED);
        return None;
    }
    for index in 0..transfer.length() {
        let item = transfer.get_index(scope, index)?;
        match v8::Local::<v8::ArrayBuffer>::try_from(item) {
            Ok(buffer) if buffer.is_detachable() => buffers.push(buffer),
            _ => {
                throw_refusal_of(scope, refusal, UNTRANSFERABLE);
                return None;
            }
        }
    }
    Some(buffers)
}

/// The most bytes [`copy_of_bytes`] copies in one call: `copy_contents`
/// panics on a length past a C `int`'s.
const COPY_SPAN: usize = 1 << 30;

/// A copy of `value` when it's a `Uint8Array` on a plain `ArrayBuffer`, what
/// a body's chunks are, made with no serializer between: a view of the same
/// span over a copy of the whole buffer, as V8's own clone of it is. `None`
/// for anything else, a detached or resizable buffer included, for a buffer
/// longer than V8's format holds, and when the copy's memory can't be had,
/// both of which V8's clone then reports.
fn copy_of_bytes<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, v8::Value>> {
    let view = v8::Local::<v8::Uint8Array>::try_from(value).ok()?;
    let buffer = view.buffer(scope)?;
    // a view on a `SharedArrayBuffer` gives it as an `ArrayBuffer`
    let is_plain = v8::Local::<v8::Value>::from(buffer).is_array_buffer()
        && !buffer.is_resizable_by_user_javascript()
        && !buffer.is_immutable()
        && !buffer.was_detached();
    if !is_plain {
        return None;
    }
    let length = buffer.byte_length();
    if u32::try_from(length).is_err() {
        return None;
    }
    let mut copy = PendingArrayBuffer::new(scope, length)?;
    let mut offset = 0;
    for span in copy.bytes_mut().chunks_mut(COPY_SPAN) {
        let bytes = v8::Uint8Array::new(scope, buffer, offset, span.len())?;
        bytes.copy_contents(span);
        offset += span.len();
    }
    let copy = copy.into_array_buffer(scope);
    let copy = v8::Uint8Array::new(scope, copy, view.byte_offset(), view.byte_length())?;
    Some(copy.into())
}

/// Writes each stack in `lists`, in order, those its own writing adds
/// included.
fn write_stacks(
    scope: &v8::PinScope<'_, '_>,
    serializer: &v8::ValueSerializer<'_>,
    lists: &Carried,
) -> Option<()> {
    let context = scope.get_current_context();
    for index in 0.. {
        // the value's own code runs in the write, and may add to the list
        let stack = match lists.stacks.borrow().get(index) {
            Some(stack) => v8::Local::new(scope, &stack.value),
            None => break,
        };
        if !serializer.write_value(context, stack)? {
            return None;
        }
    }
    Some(())
}

/// Reads each stack in `lists` and defines it on its exception's copy, as
/// the script defines a string.
fn read_stacks(
    scope: &v8::PinScope<'_, '_>,
    deserializer: &v8::ValueDeserializer<'_>,
    lists: &Carried,
) -> Option<()> {
    let context = scope.get_current_context();
    for stack in lists.stacks.borrow().iter() {
        let value = deserializer.read_value(context)?;
        let mut descriptor = v8::PropertyDescriptor::new_from_value_writable(value, true);
        descriptor.set_enumerable(false);
        descriptor.set_configurable(true);
        let key = v8::String::new(scope, "stack")?;
        v8::Local::new(scope, &stack.copy).define_property(scope, key.into(), &descriptor)?;
    }
    Some(())
}

/// The clone [`structured_clone`] returns, or `None` with what ended
/// it thrown.
fn clone_of<'s>(
    scope: &v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
    transfer: Option<v8::Local<'s, v8::Array>>,
    writer: Writer<'s>,
) -> Option<v8::Local<'s, v8::Value>> {
    let context = scope.get_current_context();
    let refusal = writer.refusal;
    let lists = Rc::clone(&writer.lists);
    let moved = transferred(scope, transfer, refusal)?;
    let serializer = v8::ValueSerializer::new(scope, Box::new(writer));
    serializer.write_header();
    for (index, buffer) in (0..).zip(&moved) {
        serializer.transfer_array_buffer(index, *buffer);
    }
    if !serializer.write_value(context, value)? {
        return None;
    }
    write_stacks(scope, &serializer, &lists)?;
    // the value's own code may have moved one elsewhere, which is refused by
    // choice: Node clones an empty buffer in its place
    if moved.iter().any(|buffer| buffer.was_detached()) {
        throw_refusal_of(scope, refusal, DETACHED);
        return None;
    }
    let bytes = serializer.release();
    let deserializer =
        v8::ValueDeserializer::new(scope, Box::new(Reader(Rc::clone(&lists))), &bytes);
    if !deserializer.read_header(context)? {
        return None;
    }
    for (index, buffer) in (0..).zip(&moved) {
        let buffer = v8::ArrayBuffer::with_backing_store(scope, &buffer.get_backing_store());
        deserializer.transfer_array_buffer(index, buffer);
    }
    let clone = deserializer.read_value(context)?;
    read_stacks(scope, &deserializer, &lists)?;
    for buffer in moved {
        buffer.detach(None);
    }
    Some(clone)
}

/// A structured clone of `value`, each buffer `transfer` lists moved into it
/// and detached in the caller once the clone is whole.
///
/// `transfer` is the script's own array, with no prototype, of attached
/// `ArrayBuffer`s, none twice, or nothing. `brand` is the key an object of
/// `deno_web`'s that is copied or refused has as its own, and `unbranded` the
/// prototypes of the platform's other classes whose objects are refused, the
/// script's own array too. `copy_ours` is called with each object in the value
/// that either names and whose prototype isn't `Object.prototype`, and returns
/// the object's copy, or an array of an exception's copy and its stack when
/// that isn't a string, or nothing for one cloned as plain data, or throws.
/// `refusal` makes a message a `DataCloneError`.
///
/// What the value's own code throws is thrown as it is, and so is V8's own
/// error for a clone it can't write or read back, for want of stack or
/// memory.
pub fn structured_clone<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    [value, transfer, brand, unbranded, copy_ours, refusal]: [v8::Local<'s, v8::Value>; 6],
) -> Option<v8::Local<'s, v8::Value>> {
    let transfer = if transfer.is_undefined() {
        None
    } else {
        Some(passed::<v8::Array>(scope, transfer)?)
    };
    if transfer.is_none()
        && let Some(copy) = copy_of_bytes(scope, value)
    {
        return Some(copy);
    }
    let brand = passed::<v8::Symbol>(scope, brand)?;
    let unbranded = if unbranded.is_undefined() {
        None
    } else {
        Some(passed::<v8::Array>(scope, unbranded)?)
    };
    let copy_ours = passed(scope, copy_ours)?;
    let refusal = passed(scope, refusal)?;
    v8::tc_scope!(let scope, scope);
    let unbranded = unbranded.map_or_else(Vec::new, |list| {
        (0..list.length())
            .filter_map(|index| list.get_index(scope, index))
            .collect()
    });
    let writer = Writer {
        lists: Rc::default(),
        brand: brand.into(),
        unbranded,
        plain: v8::Object::new(scope).get_prototype(scope),
        copy_ours,
        refusal,
        copied: Cell::new(None),
    };
    if let Some(clone) = clone_of(scope, value, transfer, writer) {
        return Some(clone);
    }
    if !scope.has_caught() && !scope.has_terminated() {
        throw_range_error(scope, UNCLONED);
    }
    scope.rethrow();
    None
}
