# Call Rexx from JavaScript

The ES module loads a WebAssembly interpreter. Each call to `loadCorrexxt` creates a session
with its own objects and files. Calls are synchronous by default. Use a worker for long
programs or when you need to stop a program from outside. Sleeps block in Node and in a worker
that supports SharedArrayBuffer and Atomics.wait. On a browser main thread, or where shared
memory is unavailable, synchronous sleeps busy-wait instead.

```js
import { loadCorrexxt } from "correxxt";

const rx = await loadCorrexxt();
try {
  const square = rx.newRoutine("square", "use arg n; return n*n");
  console.log(square(12)); // "144"
  square.destroy();

  const names = rx.runRexx("return .array~of('Ada', 'Grace')");
  if (names == null || typeof names === "string" || names instanceof Uint8Array) {
    throw new TypeError("expected a Rexx object");
  }
  names.send("APPEND", "Mary");
  console.log(names.send("AT", 3)); // "Mary"
  console.log(names.toJs()); // ["Ada", "Grace", "Mary"]
  names.destroy();
} finally {
  rx.destroy();
}
```

In a browser, serve the package files together and import `./index.js` from their directory.
In Node, import the installed package. A bundler that moves the Wasm file can pass a compiled
`WebAssembly.Module` as the `module` option. Several sessions may share a compiled module.

## Calls

- `runRexx(source, ...args)` compiles and calls a fresh Rexx routine. Return a value with
  `return`. A later call has fresh local variables. Keep objects or use `.local` to share state.
- `newRoutine(name, source)` compiles once. Call the result as a function.
- `callProgram(path, ...args)` runs a file. Supply files with
  `loadCorrexxt({ files: { "/hello.rex": "say 'Hello'" } })`. The session has an in-memory
  file system. It cannot load native libraries or start host processes.
- `object.send(name, ...args)` sends a message. JavaScript also turns `object.at(1)` into
  `object.send("AT", 1)`. Use `send` for typed TypeScript calls, operators, setters, or names
  used by the proxy. Rexx arrays count from one. `toJs()` makes a shallow copy of a
  one-dimensional array, with holes for absent slots, or `[]` for an undimensioned empty
  array. Objects in the copy still belong to the session.
- `destroy()` releases one handle. Destroying the session invalidates all its handles.

Pass strings as UTF-8 or use a `Uint8Array` for arbitrary bytes. Results that are valid UTF-8
are strings, including numeric strings. Other byte strings are returned as a `Uint8Array`.
Numbers and bigints enter Rexx as decimal text, booleans as `1` or `0`. Use text for exact
decimal values. `null` means `.nil`. `undefined` omits an argument or indicates no result.

The `stdin` option supplies input. `stdout` and `stderr` receive text, including line endings.
SAY output is delivered when the call returns. An unhandled condition throws a `RexxError`
whose `condition`, `major` and `minor` identify it. The message contains the Rexx report.

## Build from the repository

Use Rust 1.95 or later. Install the target with `rustup target add wasm32-wasip1`.
From the repository root, run `js/build.sh` and then `node js/test.mjs target/npm`.
Run `npm pack` inside `target/npm` to make a local archive.

## Call a host function from Rexx

Register a synchronous function on a session. Rexx looks for a registered function after
its usual routine search. A label, built-in or program with the same name takes precedence.

```js
rx.register("greet", name => `Hello, ${name}!`);
console.log(rx.runRexx("return greet('Ada')")); // "Hello, Ada!"
```

Register a name beginning with an ASCII letter or one of `_ . ! ?`, followed by those
characters or ASCII digits. Names are matched without regard to ASCII case. Arguments and
results cross by value. A handler can receive strings, byte arrays, `null` and `undefined`.
Other Rexx objects are refused rather than converted. It can also return a number, bigint
or boolean. Returning `undefined` works for a subroutine called with `CALL`. A function
used in an expression must return a value (44.1 otherwise).

A thrown JavaScript exception fails the routine in Rexx with SYNTAX 40.1. The original
JavaScript exception is not retained in the returned Rexx condition. If you need its
details, record them in the handler before throwing. A handler cannot enter the same
session again. A later registration under the same name replaces the earlier function.

Only expose functions that the program may call with arbitrary inputs. The in-memory WASI
device `/dev/correxxt` carries callback requests and replies and is visible to Rexx code.

## Send Rexx messages to JavaScript objects

The host controls which objects and operations the program can reach. For example, a
page can expose the document for lookup and one heading for editing.

```js
const heading = document.getElementById("title");
rx.expose("document", document, { call: ["getElementById"] });
rx.expose("heading", heading, { read: ["textContent"], write: ["textContent"] });

rx.runRexx(`
  title = .js~document~getElementById("title")
  title~textContent = "Hello from Rexx"
  say .js~heading~textContent
  ::requires "/JS.CLS"
`);
```

`JS.CLS` implements `UNKNOWN` in Rexx. A class message looks up an exposed name.
An assignment selects a writable property. A message with arguments selects a method.
With no arguments it selects a readable property or a zero-argument method.
The host checks each operation against its original permissions.

Matching ignores ASCII case. If two allowed names differ only in case, use an exact
name. Use the same explicit forms for names that already have a Rexx method or contain
spaces. Each lookup creates a Rexx wrapper. Two wrappers for the same handle share all
changes to the JavaScript object.

### Use exact JavaScript names

Give the session a name and the exact members that a program may use. The returned
function revokes access, including through existing aliases.

```js
const counter = { count: 0, increment() { return ++this.count; } };
const revoke = rx.expose("counter", counter, { read: ["count"], call: ["increment"] });
rx.runRexx(`
  c = .js~object("counter")
  say c~call("increment")
  say c~get("count")
  ::requires "/JS.CLS"
`);
revoke();
```

`JS.CLS` is a Rexx package in the session's file system. `get`, `set` and `call` use exact
JavaScript names. Allow assignment with `write: ["count"]`. Every alias refers to the
same live object until revocation or session shutdown. An object result needs either a separate exposure
or a result rule on the member that returns it. JavaScript null and undefined results both become `.nil`. A denied
operation or a JS exception raises SYNTAX 40.1. Expose only operations safe for arbitrary
guest input. The session keeps exposed objects alive until revoked or closed.

## Listen for JavaScript events

Expose a button with `call: ["addEventListener", "removeEventListener"]`. A Rexx program
can give it a function that sends a message to a Rexx object after the program returns.

```rexx
button = .js~button
listener = .js~callback(.handler~new, "clicked", 0)
button~addEventListener("click", listener)
return listener

::requires "/JS.CLS"
::class handler
::method clicked
  say "Clicked"
```

The optional third argument limits how many arguments reach Rexx. Zero ignores the DOM
event. Without a limit, the function forwards all arguments accepted by a Rexx message
send. A method can return a value to JavaScript. Callbacks run synchronously when the
session is idle. A callback during another call on that session fails.

Keep the listener for removal. Pass it to the matching `removeEventListener` call,
then send it `release` to drop the target. Destroying the session disconnects all
callbacks. Remove listeners from their event sources before shutdown.

### Queue events while the session is busy

With `async: true`, use `.js~queuedCallback(target, "clicked", 0)` to accept another
click while the previous handler waits. As with `callback`, omit the count to pass
all arguments. Queued listeners accept only scalars and copy byte arrays on submission.

A successful submission returns `undefined` immediately. A host method can safely
await that return value since it does not depend on the handler running. Delivery
starts in a later event-loop task when the session is idle, allowing the awaiting
host to make its next direct call or destroy the session on completion. A handler
that is already running still rejects concurrent direct calls. All queued listeners in one session
share a FIFO queue with room for 64 waiting events. An additional submission throws
`RangeError`. Direct calls and ordinary callbacks keep their existing entry rules.

Handler return values are discarded. A failed handler is reported to the synchronous
`onEventError(error)` session option (by default to `stderr`), then delivery continues.
Cancelling a pending Promise in a handler leaves the queue intact. Releasing a listener
drops its waiting events, lets an active handler finish and makes later submissions throw.
Destroying an idle session drops all waiting events.

### Read selected event fields

Pass `eventFields: ["type", "key"]` to `loadCorrexxt` to allow those exact names
for the session. The default is an empty list. In an async session, register a
queued keyboard listener with a true third argument.

```rexx
listener = .js~eventCallback(.handler~new, "pressed", .true)
.js~button~addEventListener("keydown", listener)
return listener

::requires "/JS.CLS"
::class handler
::method pressed
  use strict arg event
  say event~type event~key
```

Omit the third argument for direct delivery. Both forms read only the listed fields
of the first argument during JavaScript dispatch. Strings, numbers, bigints and
booleans are copied. Null and missing values become `.nil`. A non-scalar field
throws `TypeError` at submission, even if its object is separately exposed.
The read-only snapshot gives no access to the event, its target or the page.
Handle effects such as `preventDefault()` and `stopPropagation()` synchronously
in JavaScript while the browser is dispatching the event.

The wrapper stays valid across waits until the handler returns or fails, including
after cancellation. A saved wrapper can no longer read fields then. Copy a field
value in Rexx to keep it. Releasing a listener discards waiting snapshots and
leaves an active handler's snapshot valid until that handler finishes.

## Await a host operation

Use `async: true` when creating the session to let the browser or Node process events
while Rexx waits for a Promise. The engine must support WebAssembly JS Promise Integration
(JSPI). Loading an async session rejects if the engine lacks that feature.

```js
const session = await loadCorrexxt({ async: true });
try {
  session.register("lookup", async key => {
    const response = await fetch("/items/" + encodeURIComponent(key));
    if (!response.ok) throw new Error("lookup failed");
    return response.text();
  });
  console.log(await session.runRexx("return lookup('Ada')"));
} finally {
  await session.destroy();
}
```

Await program execution, routine creation and calls, message sends, `toJs()` and session
shutdown. Registration, exposure and destruction of individual object handles stay
synchronous. Handle destruction during a pending operation invalidates the proxy
immediately and defers its interpreter release until that operation returns. Registered functions and exposed methods may return Promises or thenables. A rejection
raises SYNTAX 40.1. Returning a Promise to a synchronous session also fails the call.

A Promise suspends the Rexx activity that called the host. Other activities in the
same session can run, sleep and make their own calls. Each answer goes back to
its caller, even when the Promises settle in a different order. The scheduler
gives the event loop a turn during long runs and waits for the next completion
or Rexx timer when no activity is ready.

The session still accepts one JavaScript entry at a time. Wait for that call to
finish before starting another or destroying the session. `session.cancelPending()`
fails all outstanding Promise calls with SYNTAX 40.1 and returns true if it
cancelled any. Late answers are ignored. Cancel the underlying operations in
the host if needed. Cancellation does not interrupt CPU-bound Rexx code. Ordinary event
listeners return Promises in this mode, so arrange for the host to observe failures.

For a browser check, set `CHROME` to the Chrome executable and run
`JS_PACKAGE=target/npm node tutorial/test-page.mjs` from the repository root.
The check clicks a button while the Rexx listener waits for a Promise and
verifies that removing the listener stops further calls. It also checks two
Rexx activities waiting for Promises that settle in reverse order.

The bridge package is installed at `/JS.CLS`; use the absolute path after changing the
working directory. A host can explicitly supply that path in the `files` option to
replace the package. The bridge routine names `jsBind`, `jsUnbind`, `jsReference`, `jsMembers`, `jsInvoke`, `jsRelease` are
reserved (case-insensitively) and cannot be replaced by `register`.

## Grant access to an object result

A method or getter can grant access to a result without naming every possible target.

```js
const revoke = rx.expose("document", document, {
  call: [{
    name: "getElementById",
    result: { read: ["textContent"], write: ["textContent"] },
  }],
});
try {
  rx.runRexx(`
    heading = .js~document~getElementById("title")
    if heading \\== .nil then do
      heading~textContent = "Hello"
      heading~release
    end
    ::requires "/JS.CLS"
  `);
} finally {
  revoke();
}
```

Use the same `{ name, result }` declaration in `read` for a getter. A result can itself
have result rules. The host snapshots the rules on exposure and applies them when
delivering the result, including after a Promise resolves. Scalars and missing results
keep their usual meaning even when the host revokes the parent during the call.
A simple member name still refuses unnamed object results. Each permission list must
name a member at most once; write permissions are names only, without result rules.

Repeated results of one member on one parent share a handle for the same target.
Different paths have independent handles and permissions, even for a separately named
target. A change to that target is visible through every permitted read. Use `release`
when done with a result. This invalidates every alias of that handle and its descendants.
To call a JavaScript method named release, use the explicit `call("release")` form.
Another lookup gets a fresh handle. The session refuses more than 4,096 live result
handles. Only the host can revoke a named object. Revocation
also releases all results obtained through that name, and shutdown releases everything.
A host method that accepts an object argument receives the underlying JavaScript object,
so expose only methods safe to call with any such object.

## Copy arrays and records

Use `toRexx` to create a collection handle. Send it as an ordinary argument and use
`toJs({ deep: true })` for a detached copy of the entire result. Await both operations
on an async session. A plain `toJs()` still copies just the outer Rexx Array.

```js
const rows = rx.toRexx([{ name: "Ada", amount: "9007199254740993.10" }]);
try {
  rx.runRexx(`
    use arg rows
    do row over rows
      row["name"] = row["name"]~upper
    end
  `, rows);
  console.log(rows.toJs({ deep: true })[0].name); // ADA
} finally {
  rows.destroy();
}
```

- A JS array's own indexed slots become a one-dimensional Array. Index 0 maps to 1.
  Holes and `undefined` become absent slots, including at the end. Null maps to
  `.nil`. An empty undimensioned Array also copies out as `[]`.
- Plain records become StringTables. Use bracket access with the exact key. `name`
  and `Name` are distinct. JavaScript already resolves duplicate identical keys before
  conversion. Key order is unspecified. Only own enumerable string fields are copied.
  An `undefined` field is omitted. Returned records have a null prototype, so
  `__proto__` and `constructor` are ordinary keys.
- Scalar conversion follows the call rules above, including arbitrary byte strings.
  Keys must be valid UTF-8. Lone UTF-16 surrogates are rejected. Use decimal strings
  to preserve precision and trailing zeros.
- Each occurrence of a shared collection becomes a separate copy. Cycles, accessors,
  live object handles and unsupported types fail the copy. Use ordinary records and
  arrays as inputs. The reverse direction accepts built-in Array and StringTable
  instances. No nested handles are created.
- One copy allows 32 nested collections, 16,384 total slots and fields (including
  holes), and 4 MiB of encoded data including lengths and tags.

Each direction uses one interpreter entry. Run
`node js/bench-copies.mjs target/npm` to compare reading 100 two-field records in
one copy with reading them by repeated message sends.
