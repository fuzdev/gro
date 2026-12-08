---
'@fuzdev/gro': patch
---

fix: on gro, a throw in an event listener no longer stops the run inside `dispatchEvent` with an internal `TypeError` about `dispatchEvent` in place of the program's error: the dispatch finishes, the listeners after it running, and at the next microtask checkpoint `gro run` reports the program's own error as uncaught (`error: Uncaught Error: …`, exit 1) and `gro eval` fails `module_threw` with it; Node also reports it after the dispatch, once the microtask queue is empty where the dispatch ran in a microtask (an ES module's top level, or after an `await`), and before any queued microtask where it ran in a callback the event loop calls, such as a timer's, where gro reports it at the throw's place in the queue either way
