---
'@fuzdev/gro': patch
---

fix: on gro, a throw in an event listener no longer stops the run inside `dispatchEvent` with an internal `TypeError` about `dispatchEvent` in place of the program's error: the dispatch finishes, the listeners after it running, and at the next microtask checkpoint `gro run` reports the program's own error as uncaught (`error: Uncaught Error: …`, exit 1) and `gro eval` fails `module_threw` with it; Node also reports it after the dispatch, once the microtasks already queued have run
