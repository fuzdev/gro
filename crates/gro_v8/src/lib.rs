//! gro's V8 boundary: the calls into V8 that `rusty_v8` exposes only as
//! `unsafe`, each behind a safe API, kept in one crate so every gro crate
//! but this one and `gro_sys`, its twin for system calls, stays free of
//! `unsafe`: they forbid it, and this one denies it and allows it per
//! function, each `unsafe` block beside the argument for why it's sound.
//!
//! Its `v8` is the crate `deno_core` re-exports as `deno_core::v8` (through
//! `deno_v8`, a wrapper that re-exports `v8`), so the types here are the ones
//! the runtime holds.
//!
//! - [`record_array_buffers`] gives an isolate an `ArrayBuffer` allocator
//!   that records whether its latest allocation failed
//!   ([`ArrayBufferRecord`]), which a near-heap-limit callback reads to
//!   tell an array buffer's failure from the heap's.
//! - [`PendingArrayBuffer`] is an `ArrayBuffer`'s bytes allocated by the
//!   isolate's own allocator, which V8 paces its collector by, written by
//!   the host as `&mut [u8]` before any JS can see them.
//! - [`read_into_view`] reads a file into the bytes a JS `Uint8Array`
//!   spans, and [`fill_random`] fills the bytes a view spans from the
//!   operating system's random source, while no JS can run.
//! - [`encode_utf8`] encodes a string as UTF-8 in memory it asks for and can
//!   be refused.

use std::alloc::{GlobalAlloc as _, Layout, System};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the latest allocation of an isolate's array-buffer allocator
/// failed, shared with the allocator [`record_array_buffers`] installs.
///
/// An array buffer's bytes (a typed array's, a `SharedArrayBuffer`'s) come
/// from that allocator, outside the heap. When one can't be had, V8 collects
/// all it can and calls the near-heap-limit callback, as it does for a heap
/// at its cap, and only then tries the allocation once more, so the callback
/// finds the failure recorded. An allocation that succeeds clears it, so a
/// failure V8 got past (one a collection made room for) is never read as a
/// later stop's. A resizable `ArrayBuffer`'s bytes and a `WebAssembly`
/// memory's come from V8's page allocator instead, which records nothing.
#[derive(Debug, Clone)]
pub struct ArrayBufferRecord(Arc<AtomicBool>);

impl ArrayBufferRecord {
    /// Whether the allocator's latest allocation failed. Reads one atomic,
    /// so it's safe in a near-heap-limit callback or an out-of-memory
    /// handler, on any thread.
    pub fn latest_failed(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// `params` with an `ArrayBuffer` allocator that records whether its latest
/// allocation failed, and the record it writes.
///
/// The allocator allocates as V8's default does on Linux: zeroed or not as
/// V8 asks, from the C allocator (std's `System`: `calloc` and `malloc`, or
/// `posix_memalign` for a length under the alignment), freed with `free`,
/// with V8's default largest allocation. It replaces any allocator `params`
/// held. The record is had only with the allocator
/// installed, so it always speaks for the isolate built from `params`.
#[expect(
    unsafe_code,
    reason = "rusty_v8 makes an allocator from Rust callbacks only by an `unsafe` call"
)]
pub fn record_array_buffers(params: v8::CreateParams) -> (v8::CreateParams, ArrayBufferRecord) {
    let record = ArrayBufferRecord(Arc::new(AtomicBool::new(false)));
    let handle = Arc::into_raw(Arc::clone(&record.0));
    // SAFETY: `handle` is a strong count of an `Arc<AtomicBool>`, live until
    // the allocator's `drop` (`drop_handle`) takes it back, which V8 calls
    // once, from the allocator's destructor, after its last allocation or
    // free; each callback in `RECORDING` reads `handle` as the `&AtomicBool`
    // that `new_rust_allocator` requires of a handle of type `AtomicBool`.
    // The handle is `Send + Sync`, as an allocator V8 may call on any thread
    // needs
    let allocator = unsafe { v8::new_rust_allocator(handle, &RECORDING) };
    (params.array_buffer_allocator(allocator), record)
}

/// The recording allocator's callbacks.
static RECORDING: v8::RustAllocatorVtable<AtomicBool> = v8::RustAllocatorVtable {
    allocate,
    allocate_uninitialized,
    free,
    drop: drop_handle,
    // V8's default largest allocation, `ArrayBuffer::kMaxByteLength`
    max_allocation_size: None,
};

/// The alignment the allocator gives: 16 bytes, `malloc`'s on the 64-bit
/// targets gro builds for, and what V8's default allocator gives, since
/// it calls `malloc`.
const ALIGN: usize = 16;

/// The layout of an array buffer of `len` bytes, or `None` when no
/// allocation can be that large. An empty buffer takes one byte, so every
/// layout has a size, which `System` requires; V8 asks for none (it leaves
/// an empty buffer's bytes unallocated), and `free` maps the length the
/// same way.
fn layout(len: usize) -> Option<Layout> {
    Layout::from_size_align(len.max(1), ALIGN).ok()
}

/// Allocates `len` zeroed bytes, recording whether that failed.
#[expect(
    unsafe_code,
    reason = "an allocator callback rusty_v8 calls through its vtable, and `System`'s \
              allocation, are `unsafe`"
)]
unsafe extern "C" fn allocate(record: &AtomicBool, len: usize) -> *mut c_void {
    let data = layout(len).map_or_else(std::ptr::null_mut, |layout| {
        // SAFETY: the layout has a nonzero size (`layout`)
        unsafe { System.alloc_zeroed(layout) }
    });
    record.store(data.is_null(), Ordering::SeqCst);
    data.cast()
}

/// Allocates `len` bytes, uninitialized, recording whether that failed.
#[expect(
    unsafe_code,
    reason = "an allocator callback rusty_v8 calls through its vtable, and `System`'s \
              allocation, are `unsafe`"
)]
unsafe extern "C" fn allocate_uninitialized(record: &AtomicBool, len: usize) -> *mut c_void {
    let data = layout(len).map_or_else(std::ptr::null_mut, |layout| {
        // SAFETY: the layout has a nonzero size (`layout`)
        unsafe { System.alloc(layout) }
    });
    record.store(data.is_null(), Ordering::SeqCst);
    data.cast()
}

/// Frees the `len` bytes at `data`, which [`allocate`] or
/// [`allocate_uninitialized`] gave V8.
#[expect(
    unsafe_code,
    reason = "an allocator callback rusty_v8 calls through its vtable, and `System`'s \
              deallocation, are `unsafe`"
)]
unsafe extern "C" fn free(_record: &AtomicBool, data: *mut c_void, len: usize) {
    if data.is_null() {
        return;
    }
    if let Some(layout) = layout(len) {
        // SAFETY: V8 frees only what this allocator gave it, once, with the
        // length it asked for (`ArrayBuffer::Allocator::Free`'s contract),
        // so `data` came from `System` with this same layout: `layout` maps
        // the length the allocation took it from the same way, and an
        // allocation was made only when that layout existed
        unsafe { System.dealloc(data.cast(), layout) };
    }
}

/// Takes back the strong count [`record_array_buffers`] gave the allocator,
/// as V8 destroys the allocator.
#[expect(
    unsafe_code,
    reason = "an allocator callback rusty_v8 calls through its vtable, and taking back an \
              `Arc`'s raw pointer, are `unsafe`"
)]
unsafe extern "C" fn drop_handle(handle: *const AtomicBool) {
    // SAFETY: `handle` is the pointer `Arc::into_raw` gave in
    // `record_array_buffers`, and V8 calls this once, from the allocator's
    // destructor, after which no callback reads it
    drop(unsafe { Arc::from_raw(handle) });
}

/// The bytes of an `ArrayBuffer` to be, from the isolate's own allocator.
///
/// They're held by Rust alone until
/// [`into_array_buffer`](Self::into_array_buffer) makes the buffer of them,
/// so the host writes them in place, as `&mut [u8]`, and V8 counts them as
/// it counts a buffer JS allocates.
///
/// V8 paces its collector by the array buffers it allocates itself: before
/// each one, a young collection once the young generation's buffers pass
/// twice a semi-space, and a full one, then another try, when the allocator
/// fails. Bytes Rust allocated and handed over (`rusty_v8`'s
/// `new_backing_store_from_vec`) go through none of that, so buffers JS
/// has dropped pile up until the heap's own allocations happen to collect
/// them.
///
/// It holds a backing store no `ArrayBuffer` has yet (V8's
/// `ArrayBuffer::NewBackingStore`), owned by this value alone: no handle,
/// no other store, and no JS reaches its bytes, and V8 never moves them, so
/// a borrow of them stays the only one while it lives, whatever runs in the
/// isolate meanwhile. Dropped without becoming a buffer, it frees them at
/// once. It isn't `Send`, as `rusty_v8`'s `UniqueRef` isn't, so it's
/// filled on the isolate's thread.
#[derive(Debug)]
pub struct PendingArrayBuffer(v8::UniqueRef<v8::BackingStore>);

impl PendingArrayBuffer {
    /// `len` zeroed bytes from `isolate`'s `ArrayBuffer` allocator, under
    /// V8's pacing, or `None` when they can't be had.
    ///
    /// V8 may collect garbage first, and retries a failed allocation after
    /// collecting all it can; one that still fails is `None`, as is a `len`
    /// past V8's largest `ArrayBuffer`, and the process goes on, where JS's
    /// own `new ArrayBuffer` throws a `RangeError` for the same failure.
    /// An empty buffer allocates nothing.
    pub fn new(isolate: &mut v8::Isolate, len: usize) -> Option<Self> {
        v8::ArrayBuffer::new_backing_store_with_mode(
            isolate,
            len,
            v8::BackingStoreOnFailureMode::ReturnNull,
        )
        .map(Self)
    }

    /// How many bytes it holds.
    pub fn len(&self) -> usize {
        self.0.byte_length()
    }

    /// Whether it holds none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Its bytes.
    #[expect(
        unsafe_code,
        reason = "`rusty_v8` gives a backing store's bytes as a pointer or as cells only"
    )]
    pub fn bytes(&self) -> &[u8] {
        let Some(data) = self.0.data() else {
            // a store of no bytes has no allocation
            return &[];
        };
        // SAFETY: `data` is the start of the store's `len()` bytes, one
        // allocation of the isolate's allocator, which V8 neither moves nor
        // resizes (the store isn't resizable) and frees only when the store
        // is destroyed, which the borrow of `self` rules out while the slice
        // lives; every byte is initialized, zeroed by the allocation (the
        // `ZeroInitialized` mode `new` asks for, which calls the allocator's
        // `Allocate`, whose contract zeroes them) and written only as `u8`
        // since then; no `&mut` to them exists while `self` is borrowed shared,
        // the store being this value's alone ([`PendingArrayBuffer`]); a
        // `u8` needs no alignment, and an allocation never exceeds
        // `isize::MAX` bytes
        unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), self.len()) }
    }

    /// Its bytes, to write.
    #[expect(
        unsafe_code,
        reason = "`rusty_v8` gives a backing store's bytes as a pointer or as cells only"
    )]
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        let Some(data) = self.0.data() else {
            // a store of no bytes has no allocation
            return &mut [];
        };
        // SAFETY: as in `bytes`, `data` starts the store's `len()`
        // initialized bytes, live and unmoved while `self` is borrowed;
        // and the borrow is exclusive: the store is this value's alone, so
        // no `ArrayBuffer`, no JS, and no other store can read or write
        // them, whatever runs in the isolate while the slice lives, and the
        // `&mut self` borrow rules out any other slice of them
        unsafe { std::slice::from_raw_parts_mut(data.as_ptr().cast::<u8>(), self.len()) }
    }

    /// The `ArrayBuffer` of its bytes, which JS can reach from then on and
    /// V8 frees once it's collected.
    pub fn into_array_buffer<'s>(
        self,
        scope: &v8::PinScope<'s, '_, ()>,
    ) -> v8::Local<'s, v8::ArrayBuffer> {
        v8::ArrayBuffer::with_backing_store(scope, &self.0.make_shared())
    }
}

/// Why [`read_into_view`] or [`fill_random`] wrote nothing into a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfillable {
    /// Its buffer was detached, or the view spans past its store, which an
    /// attached fixed-length buffer's view never does.
    Detached,
    /// Its buffer is a `SharedArrayBuffer`, whose bytes another thread
    /// could write as the host does.
    Shared,
    /// Its buffer is resizable or growable, so how many bytes it spans is
    /// JS's to change.
    Resizable,
}

/// Reads from `file`, where it is, into the bytes `view` spans, by one
/// `read` of the kernel's (retried when a signal interrupts it), and
/// returns how many it read; or why it can't, without reading.
///
/// Asking for the view's buffer gives it one of its own when its bytes are
/// still on V8's heap, where they could move, so the read lands in a
/// backing store V8 never moves, which the [`v8::SharedRef`] held here
/// keeps alive while it runs.
///
/// # Errors
///
/// Returns why without reading when the view's buffer is detached, a
/// `SharedArrayBuffer`, or resizable ([`Unfillable`]); the read's own
/// error is the inner `Err`.
pub fn read_into_view(
    scope: &v8::PinScope<'_, '_>,
    view: v8::Local<'_, v8::Uint8Array>,
    file: &std::fs::File,
) -> Result<std::io::Result<usize>, Unfillable> {
    use std::io::Read as _;

    // the only code that runs is std's `Read for &File`, a `read(2)` of
    // `file`'s descriptor, which reaches no other memory and calls into no V8
    let read = |bytes: &mut [u8]| loop {
        match (&*file).read(bytes) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            read => break read,
        }
    };
    with_view_bytes(scope, view.into(), read)
}

/// Fills the bytes `view` spans, where they are, from the operating
/// system's random source; or says why it can't. A view of no bytes is
/// filled with none.
///
/// # Errors
///
/// Returns why without filling any when the view's buffer is detached, a
/// `SharedArrayBuffer`, or resizable ([`Unfillable`]); the source's own
/// error is the inner `Err`.
pub fn fill_random(
    scope: &v8::PinScope<'_, '_>,
    view: v8::Local<'_, v8::ArrayBufferView>,
) -> Result<Result<(), getrandom::Error>, Unfillable> {
    // the only code that runs is the `getrandom` crate's, which fills the
    // bytes from the kernel, reaches them no other way, and calls into no V8
    with_view_bytes(scope, view, getrandom::fill)
}

/// What `write` returns of the bytes `view` spans, or why it can't have
/// them. `write` must call into no V8, which the two callers above hold.
#[expect(
    unsafe_code,
    reason = "`rusty_v8` gives a backing store's bytes as a pointer or as cells only"
)]
fn with_view_bytes<R>(
    scope: &v8::PinScope<'_, '_>,
    view: v8::Local<'_, v8::ArrayBufferView>,
    write: impl FnOnce(&mut [u8]) -> R,
) -> Result<R, Unfillable> {
    let buffer = view.buffer(scope).ok_or(Unfillable::Detached)?;
    if buffer.was_detached() {
        return Err(Unfillable::Detached);
    }
    let store = buffer.get_backing_store();
    if store.is_shared() {
        return Err(Unfillable::Shared);
    }
    if store.is_resizable_by_user_javascript() {
        return Err(Unfillable::Resizable);
    }
    let (offset, len) = (view.byte_offset(), view.byte_length());
    let Some(data) = store.data() else {
        // a store of no bytes has no allocation, and a view of it spans none
        return Ok(write(&mut []));
    };
    if offset
        .checked_add(len)
        .is_none_or(|end| end > store.byte_length())
    {
        // a fixed-length buffer's views stay within it while it's attached
        return Err(Unfillable::Detached);
    }
    // SAFETY: `data` starts a backing store of at least `offset + len`
    // bytes, checked above, neither shared nor resizable, so its length is
    // fixed; `store`, a `SharedRef`, keeps it alive, and V8 never moves a
    // store's bytes, while the slice lives, which is only for the call
    // below; every byte is initialized (a store's bytes are zeroed or
    // written as it's made). Nothing else reads or writes them while it
    // lives: the only code that runs is `write`, which each caller holds to
    // call into no V8, so it runs no JS and no collection, and this function
    // holds no other view of the store; and no op or native function of the
    // runtime moves a non-shared buffer's bytes to another thread (a
    // `JsBuffer` is `Send`, so that rests on what the runtime registers, not
    // on a type). A `u8` needs no alignment, and an allocation never exceeds
    // `isize::MAX` bytes.
    let bytes =
        unsafe { std::slice::from_raw_parts_mut(data.as_ptr().cast::<u8>().add(offset), len) };
    Ok(write(bytes))
}

/// The least memory [`encode_utf8`] gives back, since doing so for less costs
/// a short string more time than the memory is worth.
const SLACK: usize = 1024;

/// `string` as UTF-8, each lone surrogate a U+FFFD, or `None` when memory
/// for the most its units can take can't be had.
///
/// That's twice its length for Latin-1, ASCII included, and three times it
/// for UTF-16, so one pass encodes it. What the text leaves of that memory
/// is never written, and is given back from 1 KiB up.
#[expect(
    unsafe_code,
    reason = "a scope lends its isolate mutably only when it's held mutably"
)]
pub fn encode_utf8(
    scope: &v8::PinScope<'_, '_, ()>,
    string: v8::Local<'_, v8::String>,
) -> Option<String> {
    // SAFETY: the pointer is the isolate's of a live scope, so it isn't null
    // and the isolate outlives this call, on whose thread it's entered; an
    // `Isolate` is that pointer alone and drops nothing. The calls it's lent
    // to run no JS
    let mut isolate = unsafe { v8::Isolate::from_raw_isolate_ptr(scope.as_raw_isolate_ptr()) };
    // to view a string made by joining, V8 first copies it into one piece, and
    // ends the process without room for that, so it's viewed before the
    // text's memory is taken
    let most = match v8::ValueView::new(&mut isolate, string).data() {
        v8::ValueViewData::OneByte(units) => units.len() * 2,
        v8::ValueViewData::TwoByte(units) => units.len() * 3,
    };
    let mut text = String::new();
    // all that `write_utf8_into` reserves, so it allocates nothing
    text.try_reserve_exact(most).ok()?;
    string.write_utf8_into(&mut isolate, &mut text);
    if text.capacity() - text.len() >= SLACK {
        text.shrink_to_fit();
    }
    Some(text)
}
