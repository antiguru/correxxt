# Call Rexx from JavaScript

The ES module loads a WebAssembly interpreter. Each call to `loadCorrexxt` creates a session
with its own objects and files. Calls on that session are synchronous. Use a worker for long
programs or when you need to stop a program from outside.

```js
import { loadCorrexxt } from "correxxt";

const rx = await loadCorrexxt();
try {
  const square = rx.newRoutine("square", "use arg n; return n*n");
  console.log(square(12)); // "144"
  square.destroy();

  const names = rx.runRexx("return .array~of('Ada', 'Grace')");
  names.append("Mary");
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
  `object.send("AT", 1)`. Use `send` for operators, setters, or names used by the proxy.
  Rexx arrays count from one. `toJs()` makes a shallow JavaScript array with holes for absent
  slots. Objects in the copy still belong to the session.
- `destroy()` releases one handle. Destroying the session invalidates all its handles.

Pass strings as UTF-8 or use a `Uint8Array` for arbitrary bytes. Results that are valid UTF-8
are strings, including numeric strings. Other byte strings are returned as a `Uint8Array`.
Numbers and bigints enter Rexx as decimal text, booleans as `1` or `0`. Use text for exact
decimal values. `null` means `.nil`. `undefined` omits an argument or indicates no result.

The `stdin` option supplies input. `stdout` and `stderr` receive text, including line endings.
SAY output is delivered when the call returns. An unhandled condition throws a `RexxError`
whose `condition`, `major` and `minor` identify it. The message contains the Rexx report.

## Build from the repository

Install the Rust target with `rustup target add wasm32-wasip1`. Run `js/build.sh` from the
repository root, then `node js/test.mjs target/npm`. Run `npm pack` inside `target/npm` to
make a local archive.

## Call a host function from Rexx

Register a synchronous function on a session. Rexx looks for a registered function after
its usual routine search. A label, built-in or program with the same name takes precedence.

```js
rx.register("greet", name => `Hello, ${name}!`);
console.log(rx.runRexx("return greet('Ada')")); // "Hello, Ada!"
```

Arguments and results cross by value. A handler can receive strings, byte arrays, `null`
and `undefined`. It can also return a number, bigint or boolean. Returning `undefined`
works for a subroutine called with `CALL`. A function used in an expression must return a
value. Throwing an exception fails the routine in Rexx. A handler cannot enter the same
session again. A later registration under the same name replaces the earlier function.

Only expose functions that the program may call with arbitrary inputs. The in-memory WASI
device `/dev/correxxt` carries callback requests and replies and is visible to Rexx code.
