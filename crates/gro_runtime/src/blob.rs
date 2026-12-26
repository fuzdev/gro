//! A blob's bytes, read for a `Response` made of one
//! (`js/fetch_classes.js`): its parts copied into one buffer in the call,
//! where `deno_web`'s own read hands each part to a promise.
//!
//! It carries no authority: a blob's parts are bytes the run made, held in
//! its own store, and a part is named by the id its blob keeps. Eval, which
//! has no blobs, refuses it with `deno_web`'s ops on them.

use std::sync::Arc;

use deno_core::error::ModuleLoaderError as JsErrorBox;
use deno_core::futures::FutureExt as _;
use deno_core::{OpState, op2};
use deno_web::BlobStoreTrait;

use crate::host::copied::{UNALLOCATED_BUFFER, with_room};

/// The bytes of the parts `ids` name, in order, as one new `Uint8Array`. An
/// id that names no part throws, which only a script out of step with
/// `deno_web`'s blobs could pass, and so does a part whose bytes aren't in
/// memory, which no part in gro's store is. Parts that add up to more than
/// can be allocated, which a blob holding one part many times has at little
/// cost, are a `RangeError`, as the blob's own read of them is.
#[op2]
#[buffer]
pub fn op_gro_blob_bytes(
    state: &OpState,
    #[scoped] ids: Vec<String>,
) -> Result<Vec<u8>, JsErrorBox> {
    let store = state.borrow::<Arc<dyn BlobStoreTrait>>();
    let missing = || JsErrorBox::type_error("Blob part not found");
    let mut parts = Vec::with_capacity(ids.len());
    for id in ids {
        let id = id.parse().map_err(|_| missing())?;
        parts.push(store.get_part(&id).ok_or_else(missing)?);
    }
    let size = parts
        .iter()
        .try_fold(0_usize, |size, part| size.checked_add(part.size()));
    let mut bytes = size
        .and_then(with_room)
        .ok_or_else(|| JsErrorBox::range_error(UNALLOCATED_BUFFER))?;
    for part in &parts {
        let read = part.read().now_or_never();
        bytes.extend_from_slice(
            read.ok_or_else(|| JsErrorBox::type_error("Blob part is not in memory"))?,
        );
    }
    Ok(bytes)
}
