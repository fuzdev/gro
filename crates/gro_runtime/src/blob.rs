//! A blob's bytes, read for a `Request` or a `Response` made of one, or of a
//! form with a file (`js/fetch_classes.js`): its parts copied into one buffer
//! in the call, where `deno_web`'s own read hands each part to a promise.
//!
//! It carries no authority: a blob's parts are bytes the run made, held in
//! its own store, and a part is named by the id its blob keeps. Eval, which
//! has no blobs, refuses it with `deno_web`'s ops on them.

use std::sync::Arc;

use deno_core::futures::FutureExt as _;
use deno_web::BlobPart;

use crate::bootstrap::functions::passed;
use crate::host::copied::{UNALLOCATED_BUFFER, with_room};
use crate::host::{throw_range_error, throw_type_error};
use crate::runtime_state::state_of;

/// A part of what [`blob_bytes`] reads.
enum Part<'s> {
    /// A blob's, in the run's store.
    Stored(Arc<dyn BlobPart + Send + Sync>),
    /// The script's own bytes, a form's text between its files.
    Own(v8::Local<'s, v8::Uint8Array>),
}

/// The bytes of `parts`, an array with no prototype of `Uint8Array`s and of
/// the ids of blobs' parts, in order, as one new `Uint8Array`. An
/// id that names no part throws, which only a script out of step with
/// `deno_web`'s blobs could pass, and so does a part whose bytes aren't in
/// memory, which no part in gro's store is. Parts that add up to more than
/// can be allocated, which a blob holding one part many times has at little
/// cost, are a `RangeError`, as the blob's own read of them is.
pub fn blob_bytes<'s>(
    scope: &v8::PinScope<'s, '_>,
    [given]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    let given = passed::<v8::Array>(scope, given)?;
    let state = state_of(scope);
    let mut parts = Vec::new();
    let mut size = Some(0_usize);
    for index in 0..given.length() {
        let item = given.get_index(scope, index)?;
        let (part, part_size) = if let Ok(bytes) = v8::Local::<v8::Uint8Array>::try_from(item) {
            (Part::Own(bytes), bytes.byte_length())
        } else {
            let id = item.to_rust_string_lossy(scope);
            let part = state
                .as_ref()
                .zip(id.parse().ok())
                .and_then(|(state, id)| state.blobs.get_part(&id));
            let Some(part) = part else {
                throw_type_error(scope, "Blob part not found");
                return None;
            };
            let part_size = part.size();
            (Part::Stored(part), part_size)
        };
        size = size.and_then(|size| size.checked_add(part_size));
        parts.push(part);
    }
    let Some(mut bytes) = size.and_then(with_room) else {
        throw_range_error(scope, UNALLOCATED_BUFFER);
        return None;
    };
    for part in &parts {
        match part {
            Part::Stored(part) => {
                let Some(read) = part.read().now_or_never() else {
                    throw_type_error(scope, "Blob part is not in memory");
                    return None;
                };
                bytes.extend_from_slice(read);
            }
            Part::Own(own) => {
                let mut storage = [0; v8::TYPED_ARRAY_MAX_SIZE_IN_HEAP];
                bytes.extend_from_slice(own.get_contents(&mut storage));
            }
        }
    }
    let len = bytes.len();
    let store = v8::ArrayBuffer::new_backing_store_from_vec(bytes).make_shared();
    let buffer = v8::ArrayBuffer::with_backing_store(scope, &store);
    v8::Uint8Array::new(scope, buffer, 0, len).map(Into::into)
}
