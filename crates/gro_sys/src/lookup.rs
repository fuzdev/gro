//! What the C library says of a name lookup that failed.

use std::ffi::CStr;

/// The C library's words for `code`, one of `getaddrinfo`'s own errors
/// (`EAI_NONAME`), as std's lookup gives them, which keeps no number. A number
/// that's none of them has words too.
#[expect(
    unsafe_code,
    reason = "std gives a lookup's error as text alone, and a libc call is `unsafe`"
)]
pub fn lookup_error_text(code: i32) -> &'static CStr {
    // SAFETY: `gai_strerror` takes any integer and returns a NUL-terminated
    // string of the C library's own, never null, which nothing frees or writes
    unsafe { CStr::from_ptr(libc::gai_strerror(code)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_error_has_words_of_its_own() {
        let texts = [
            libc::EAI_NONAME,
            libc::EAI_NODATA,
            libc::EAI_AGAIN,
            libc::EAI_FAIL,
            i32::MAX,
        ]
        .map(lookup_error_text);
        for (index, text) in texts.iter().enumerate() {
            assert!(
                !text.is_empty() && !texts[..index].contains(text),
                "{text:?}"
            );
        }
    }
}
