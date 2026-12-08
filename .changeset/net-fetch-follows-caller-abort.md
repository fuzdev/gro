---
'@fuzdev/gro': patch
---

fix: on the Node gro, `net.fetch` follows the caller's `signal`, from `init` or else the input `Request`, into a signal it derives, so an abort reaches the send, each redirect hop, and the response's body even when the caller's own earlier listener calls `stopImmediatePropagation`, where on Node 24 the fetch hung, as a read of the response's body did; the rejection is still the signal's reason
