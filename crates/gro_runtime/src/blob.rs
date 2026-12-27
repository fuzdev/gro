//! A blob's bytes, read for a `Request` or a `Response` made of one
//! (`js/fetch_classes.js`): its parts copied into one buffer in the call,
//! where `deno_web`'s own read hands each part to a promise.
//!
//! It carries no authority: a blob's parts are bytes the run made, held in
//! its own store, and a part is named by the id its blob keeps. Eval, which
//! has no blobs, refuses it with `deno_web`'s ops on them.

use deno_core::futures::FutureExt as _;

use crate::bootstrap::functions::passed;
use crate::host::copied::{UNALLOCATED_BUFFER, with_room};
use crate::host::{throw_range_error, throw_type_error};
use crate::runtime_state::state_of;

/// The bytes of the parts `ids`, an array of strings with no prototype,
/// name, in order, as one new `Uint8Array`. An
/// id that names no part throws, which only a script out of step with
/// `deno_web`'s blobs could pass, and so does a part whose bytes aren't in
/// memory, which no part in gro's store is. Parts that add up to more than
/// can be allocated, which a blob holding one part many times has at little
/// cost, are a `RangeError`, as the blob's own read of them is.
pub fn blob_bytes<'s>(
    scope: &v8::PinScope<'s, '_>,
    [ids]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    let ids = passed::<v8::Array>(scope, ids)?;
    let state = state_of(scope);
    let mut parts = Vec::new();
    for index in 0..ids.length() {
        let id = ids.get_index(scope, index)?.to_rust_string_lossy(scope);
        let part = state
            .as_ref()
            .zip(id.parse().ok())
            .and_then(|(state, id)| state.blobs.get_part(&id));
        let Some(part) = part else {
            throw_type_error(scope, "Blob part not found");
            return None;
        };
        parts.push(part);
    }
    let size = parts
        .iter()
        .try_fold(0_usize, |size, part| size.checked_add(part.size()));
    let Some(mut bytes) = size.and_then(with_room) else {
        throw_range_error(scope, UNALLOCATED_BUFFER);
        return None;
    };
    for part in &parts {
        let Some(read) = part.read().now_or_never() else {
            throw_type_error(scope, "Blob part is not in memory");
            return None;
        };
        bytes.extend_from_slice(read);
    }
    let len = bytes.len();
    let store = v8::ArrayBuffer::new_backing_store_from_vec(bytes).make_shared();
    let buffer = v8::ArrayBuffer::with_backing_store(scope, &store);
    v8::Uint8Array::new(scope, buffer, 0, len).map(Into::into)
}
