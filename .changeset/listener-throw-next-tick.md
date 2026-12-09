---
'@fuzdev/gro': patch
---

fix: `gro run` and `gro eval` report an event listener's throw where Node does, from a next tick: once the microtask queue is empty when the dispatch ran in a microtask or the evaluation of the entry's module graph, so the microtasks queued after it and the code after a later `await` run first, and before a timer callback's microtasks when it ran there; a module's own throw from the same drain is reported over it, and it over the rejections no one handled; in a module an `import()` loads, the throw is still reported before the microtasks its evaluation queued, where Node runs them first

fix: `gro eval` can now fail as `timeout` or `heap` rather than `module_threw` when its JS keeps running after a listener's throw, since the throw is reported only once the microtask queue drains
