# Embedding correxxt

Suppose a form asks for a name and displays a greeting. The application knows how to
read the field. A Rexx routine decides how to greet the person. The application can
run the routine again whenever the field changes, keeping the same interpreter.

## Choose how to call Rexx

For a single run, [`run_program` in Rust](#rust) and [`RexxStart` in C](#the-sdk-example)
give the host the value of `RETURN` separately from what `SAY` writes.
A [web page can run the command](#webassembly) and collect its output and exit status.
If the program returns an object you want to use later, keep the interpreter alive in
a [Rust session](#rust), a [JavaScript session](#javascript) or a
[C++ interpreter instance](#c-interpreter-instance).

A Rexx method can [handle a button click](#handle-a-button-click-in-rexx) and update
the page. A script you run with `rexx` can [load a Rust library](#load-a-rust-package-from-rexx)
without a separate host program.

The Rust, JavaScript and C++ hosts below run the same Rexx routine. It calls a
function named `guest` that the host supplies and returns an array of greetings.
The host then sends the array the message `AT` with the index `1` and prints
`Hello, Ada`.

```rexx
return .array~of('Hello,' guest())
```

[Run both sides in the playground](https://antiguru.github.io/correxxt/playground/#program=say%20greetings%28%29%7Eat%281%29%0Aexit%0A%0Agreetings%3A%0A%20%20return%20.array%7Eof%28%27Hello%2C%27%20guest%28%29%29%0A%0Aguest%3A%0A%20%20return%20%27Ada%27).
Here a Rexx caller sends the message and a local routine supplies the name.
Try returning a second greeting in the array and changing the index to `2`.
In the host examples, change the name in the callback and leave the Rexx code alone.

## Rust

Use `correxxt::run_program` to run source text on a fresh interpreter.
An `Invocation` supplies the argument, input and working directory.
The `Outcome` keeps the return value, output streams, exit code and error separate.
The [Rust API reference](https://antiguru.github.io/correxxt/api/) includes a runnable
example that checks both what the program prints and what it returns.

A `Session` stays on the thread that created it. The session looks for a registered
function when Rexx cannot otherwise resolve the name. The callback below returns the
name as bytes. The result of the routine is an object that the host can pass back to
the same session.

To run this example from an application beside a correxxt checkout, add
`correxxt = { path = "../correxxt/src/correxxt" }` under `[dependencies]` in
`Cargo.toml`. Save the program as `src/main.rs` and run `cargo run`.

```rust
use correxxt::session::{Error, Scalar, Session, Value};

fn main() -> Result<(), Error> {
    let mut rx = Session::new()?;
    rx.register(b"guest", Box::new(|_| Ok(Some(Scalar::Bytes(b"Ada".to_vec())))));
    let routine = rx.new_routine(b"greetings", b"return .array~of('Hello,' guest())")?;
    let Some(Value::Object(greetings)) = rx.call(&routine, &[])? else {
        panic!("expected an array");
    };
    let Some(Value::Bytes(text)) = rx.send(&greetings, b"AT", &[Some(Value::from("1"))])? else {
        panic!("expected a greeting");
    };
    assert_eq!(text, b"Hello, Ada");
    println!("{}", String::from_utf8_lossy(&text));
    Ok(())
}
```

Keep `routine` to call it again without parsing its source again. Each call gets new
local variables, but the session keeps its objects and installed packages. Dropping
the last copy of a handle lets the session release its reference on the next entry.
Call `rx.close()` if you need the final output and diagnostics before the session ends.

### Call a Rust function from Rexx

Use a `Session` when several calls share an interpreter. Add `correxxt` and the optional
`correxxt-macros` crate to the host program. The `routine` attribute keeps the Rust function
callable and provides a `register` function under the same name.

```rust
use correxxt::session::{Session, Value};
use correxxt_macros as rexx;

#[rexx::routine]
fn greet(name: String, greeting: Option<String>) -> String {
    format!("{}, {name}!", greeting.as_deref().unwrap_or("Hello"))
}

fn main() -> Result<(), correxxt::session::Error> {
    let mut rx = Session::new()?;
    greet::register(&mut rx);
    let answer = rx.run(b"return greet('Ada')", &[])?;
    assert!(matches!(answer, Some(Value::Bytes(s)) if s == b"Hello, Ada!"));
    Ok(())
}
```

Registration applies to this session. Rexx tries its usual routine search first.
Use a module-level, synchronous function. Parameters are converted from left to right
before the function runs.

| Rust parameter | Rexx argument |
| --- | --- |
| `Vec<u8>` | A string, including arbitrary bytes |
| `String` | A UTF-8 string |
| `Scalar` | A string or `.nil` |
| `RexxNumber` | A Rexx decimal, including exponent notation. A nonnumeric string raises 88.902. |
| `i8` through `i64`, `u8` through `u64` | A whole number in range under the [native conversion rules](../spec/src/native/calls.md#arguments). A bad value raises 88.907. |
| `bool` | Exactly `0` or `1`. Any other string raises 34.901. |
| `Option<T>` | An omitted argument gives `None`. A supplied argument must convert to `T`. |

Use `Option<Scalar>` to distinguish omission, `.nil` and the empty string. Other Rexx
objects are refused without calling their methods. A missing required argument raises
88.901, an incompatible string argument raises 88.909, and extra arguments raise 88.922.

Return a string, bytes, a `Scalar`, a collection, a number or a boolean. Returning `()` drops `RESULT` on `CALL` and raises
44.1 in an expression. A fallible function can return `Result<T, RoutineError>`.
The traits `FromRexx` and `IntoRexx` and the error type live in
`correxxt::session::routine`. For a handwritten adapter, use `Session::register_routine`.
Use `Session::register` for a callback that takes a slice of scalar arguments.

### Copy a Rexx collection

Use `Array`, `Directory` and `Stem` from `correxxt::session::routine` or
`correxxt_api::routine` for parameters and results. The adapter reads only
the requested positions. A collection contains strings and `.nil`. A nested
object raises 88.909, so a cycle cannot trigger a recursive copy. The wrong
collection class or a multidimensional array raises 88.914.

```rust
use correxxt::session::routine::Array;

#[correxxt_macros::routine]
fn reverse_slots(mut input: Array) -> Array {
    input.0.reverse();
    input
}
# fn main() -> Result<(), correxxt::session::Error> {
#     let mut rx = correxxt::session::Session::new()?;
#     reverse_slots::register(&mut rx);
#     rx.run(b"if reverse_slots(.array~of(1,2))[1] <> 2 then raise syntax 93.900", &[])?;
#     Ok(())
# }
```

`Array` holds a vector starting at Rexx index 1. A hole is `None`, even at
the end. A stored `.nil` is `Some(Scalar::Nil)`. `Directory` holds pairs of
byte keys and scalars. Use ordinary data entries. The session reads stored
entries directly and the native adapter uses `ALLINDEXES` and `AT`, which
can run directory methods. Indexes are case-sensitive. For repeated keys
on return, the last value wins.

A `Stem` has a `default` and a directory of assigned `tails`. An unassigned
default is copied as the stem's name. Returning any collection builds a new
object. The caller's object and any aliases remain unchanged.

### Use the caller's numeric settings

A `RexxNumber` keeps all the digits supplied by the caller. Returning one applies
Rexx unary plus and writes the result under its `NUMERIC DIGITS` and `FORM`.
Its `equal` method compares numbers under `DIGITS` and `FUZZ`. Its `checked_add`
method uses the same decimal addition as Rexx's `+` operator. For example,
a call of `total('0.1', '0.2')` returns `0.3`.

```rust
use correxxt::session::routine::{RexxNumber, RoutineError};

#[correxxt_macros::routine]
fn total(a: RexxNumber, b: RexxNumber) -> Result<RexxNumber, RoutineError> {
    a.checked_add(&b)
}
# fn main() -> Result<(), correxxt::session::Error> {
#     let mut rx = correxxt::session::Session::new()?;
#     total::register(&mut rx);
#     rx.run(b"if total(0.1,0.2) <> 0.3 then raise syntax 93.900", &[])?;
#     Ok(())
# }
```

Session routines and native library routines see the caller's settings.
A native method context has no access to them, so a method uses the defaults
of 9 digits, zero fuzz and scientific form. A fixed-width integer follows
native integer conversion even at low `DIGITS`. For example, a quoted
`'12345'` still reaches an `i32` parameter as 12345 under `NUMERIC DIGITS 3`.

### Group Rust routines and methods

A host can keep a table of routines and install them together in a session.
Use `correxxt-api` and `correxxt-macros` for the table. Only the host needs
the `correxxt` crate.

```rust
use correxxt::session::{Session, Value};
use correxxt_macros as rexx;

#[rexx::routine(native)]
fn rxbytesdemo(value: Vec<u8>) -> Vec<u8> {
    value
}

#[rexx::package(routines(rxbytesdemo))]
struct Demo;

fn install(rx: &mut Session) {
    for &(name, call) in Demo::ROUTINES {
        rx.register_routine(name.to_bytes(), call);
    }
}

fn main() -> Result<(), correxxt::session::Error> {
    let mut rx = Session::new()?;
    install(&mut rx);
    let answer = rx.run(b"return rxbytesdemo('00ff'x)", &[])?;
    assert!(matches!(answer, Some(Value::Bytes(s)) if s == [0, 255]));
    Ok(())
}
```

`#[rexx::method(init)]` adapts a function that constructs a Rust value.
`#[rexx::method]` passes a mutable reference to that value as the first
parameter. List these functions in `methods(...)` alongside `routines(...)`
to populate `Demo::METHODS`. Each method adapter takes a separate state
slot and an argument cursor. The caller supplies the slot for that receiver.

The [counter example](../src/macros/tests/method.rs) stores four bytes in
a Rexx instance variable. The Rust type implements `correxxt_api::method::State`
to decode and encode them. Decode checks the input because other methods
can replace the bytes. A failed call leaves the old state intact and a copy
of the receiver can change independently. Use this approach for values
that can be reconstructed on each call.

### Load a Rust package from Rexx

Use `::requires` to load Rust routines from a script. For example, build a
library called `greetings` that exports one routine, `rxgreet`. Create the crate
beside a checkout named `correxxt`. Start in their parent directory.

```sh
cargo new --lib greetings
cd greetings
```

Replace the empty `[dependencies]` section in `Cargo.toml` with these two sections.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
correxxt-api = { path = "../correxxt/src/api" }
correxxt-macros = { path = "../correxxt/src/macros" }
```

Save this code as `src/lib.rs`.

```rust
pub mod greetings {
    use correxxt_macros as rexx;

    #[rexx::routine(native)]
    fn rxgreet(name: String) -> String {
        format!("Hello, {name}")
    }

    #[rexx::package(library, routines(rxgreet))]
    pub struct Package;
}
```

`routine(native)` adapts the function for a package table. The `library` option
on `package` exports that table through `RexxGetPackage`. Use it once per library.
The library uses the calling interpreter's context tables, so the same binary
can run under correxxt and ooRexx.

Save the caller as `hello.rex`. The directive names the library and the call names
the routine.

```rexx
say rxgreet('Ada')
::requires 'greetings' library
```

On Linux, build the library and put its directory on the loader's search path
for this invocation. With `rexx` on your `PATH`, the script prints `Hello, Ada`.

```sh
cargo build
LD_LIBRARY_PATH="$PWD/target/debug${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" rexx hello.rex
```

Load only trusted libraries. They run in the interpreter's process.
The WebAssembly build does not load native libraries.

### Export methods for a Rexx class

The [Rust example](../src/macros/examples/rxcounter.rs) exports routines
and a counter's methods. The [Rexx program](../src/macros/examples/rxcounter.rex)
declares the class and binds the methods. From a Linux checkout with a built
interpreter, run the example under the [memory cap](developing.md#memory-cap).

```sh
cargo build --locked -p correxxt-macros --example rxcounter
LD_LIBRARY_PATH="$PWD/target/debug/examples:$PWD/target/debug" \
    target/debug/rexx src/macros/examples/rxcounter.rex
```

Rexx resolves `rxcounter` to `librxcounter.so` on Linux.

```rexx
counter = .Counter~new
say counter~add(2)
::requires 'rxcounter' library
::class Counter
::method init external 'LIBRARY rxcounter counter_init'
::method add external 'LIBRARY rxcounter counter_add'
```

The native adapter reserves `RXSTATE` in the receiver's class scope.
It holds the scope guard while it decodes the old bytes, calls the method
and saves the new bytes. A failed conversion, a returned error or an
unwinding panic leaves the old bytes in place. An unwinding panic raises
40.1. The default Rust panic hook still writes to standard error. With
`panic = "abort"` the process exits instead.

### Call Rexx from a Rust library

Mark a parameter of a native routine or method with `#[rexx(object)]`
to borrow that Rexx argument. For example, a library can accept a Rexx
visitor with a `visit` method and pass it a byte string.

```rust
use correxxt_api::extension::Object;
use correxxt_api::routine::{RoutineError, Scalar};

#[correxxt_macros::routine(native)]
fn apply(#[rexx(object)] visitor: Object<'_>, input: Scalar) -> Result<Scalar, RoutineError> {
    visitor.send(c"VISIT", vec![Some(input)])?.ok_or(RoutineError::Failed)
}
# fn main() {
#     let _ = <apply::Entry as correxxt_api::routine::Routine>::NAME;
# }
```

Use `object.call(arguments)` for a Rexx `Routine` object. Both operations
accept a vector of scalar arguments. A `None` omits one argument and
`Some(Scalar::Nil)` passes `.nil`. Choose any `FromRexx` result type.
An absent result gives `Ok(None)`. A Rexx condition stays pending for
the caller and prevents a method's new state from being saved.

The object belongs to the current invocation. It cannot be sent to another
thread or stored for a later call. A callback runs synchronously and can
re-enter Rexx. Avoid recursive updates of the same receiver. A Rust method
works on a private copy and commits it only after the callback returns.
Standalone calls through a package table have no interpreter and return
`RoutineError::Failed` if asked to borrow an object.

## JavaScript

The [JavaScript package](../js/README.md) lets Node or a browser call a Rexx routine
and send messages to its result. It loads `correxxt_session.wasm` and creates an
interpreter for each call to `loadCorrexxt()`. The [playground module](#webassembly)
runs the command instead.

The session package has the [same Rust version requirement as the interpreter](running.md#from-source).
Install the WASI target and build the package from the repository root.

```sh
rustup target add wasm32-wasip1
js/build.sh
```

### Call a Rexx routine from JavaScript

Save this example as `hello.mjs` in the repository root and run `node hello.mjs`.
Loading the interpreter is asynchronous. Calls on the session are synchronous by
default. Use a worker if a synchronous call might delay the page.

```js
import { loadCorrexxt } from "./target/npm/index.js";

const rx = await loadCorrexxt();
try {
  rx.register("guest", () => "Ada");
  const routine = rx.newRoutine("greetings", "return .array~of('Hello,' guest())");
  const greetings = routine();
  console.log(greetings.send("AT", 1));
  greetings.destroy();
  routine.destroy();
} finally {
  rx.destroy();
}
```

Use `rx.newRoutine` to compile a routine once and call it repeatedly. For a single
call, `rx.runRexx(source, ...args)` compiles and runs the source in the session.
A JavaScript proxy keeps its Rexx object alive until you destroy the proxy or its
session. A string result crosses by value, so the greeting survives `rx.destroy()`.
Register only functions the program may call with arbitrary arguments.
Wait for the current call to finish before entering the same session again.

### Handle a button click in Rexx

The page supplies three objects. Rexx can read the name, write the greeting
and attach or remove a listener. Each click sends `clicked` to the same
`Greeter` object, even after the program that created it has returned.

Save this page as `target/npm/form.html` alongside the built package.

```html
<!doctype html>
<meta charset="utf-8">
<title>Greet a visitor</title>
<label>Name <input id="name" value="Ada"></label>
<button id="greet" disabled>Greet</button>
<output id="result"></output>
<button id="stop" disabled>Disconnect</button>
<script type="module">
  import { loadCorrexxt } from "./index.js";

  const rx = await loadCorrexxt();
  const button = document.getElementById("greet");
  const stop = document.getElementById("stop");
  rx.expose("field", document.getElementById("name"), { read: ["value"] });
  rx.expose("result", document.getElementById("result"), { write: ["textContent"] });
  rx.expose("button", button, { call: ["addEventListener", "removeEventListener"] });

  const listener = rx.runRexx(`
    listener = .js~callback(.Greeter~new, "clicked", 0)
    .js~button~addEventListener("click", listener)
    return listener

    ::requires "/JS.CLS"
    ::class Greeter
    ::method clicked
      .js~result~textContent = "Hello," .js~field~value
  `);

  button.disabled = stop.disabled = false;
  stop.onclick = () => {
    button.disabled = stop.disabled = true;
    rx.runRexx(`
      use arg listener
      .js~button~removeEventListener("click", listener)
      listener~release
      ::requires "/JS.CLS"
    `, listener);
    listener.destroy();
    rx.destroy();
  };
</script>
```

From the repository root, serve the package over HTTP.

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/npm
```

Open [the form](http://127.0.0.1:8000/form.html) and click **Greet**.
Change the name and click again. The method reads the field on each click.
**Disconnect** removes the listener, releases its Rexx target and closes the session.

The package supplies `/JS.CLS`. It translates Rexx messages into operations on
the objects named by `rx.expose`. For example, `.js~field~value` reads the
`value` property of the input. Matching ignores ASCII case. Use
[explicit names](../js/README.md#use-exact-javascript-names) when a name conflicts
with a Rexx method. The function returned by `rx.expose` revokes access through
all references to the object.

The `0` in `.js~callback` tells the listener to ignore the browser's event
argument. Keep the listener so you can pass the same function to
`removeEventListener` before you release it.

### Wait for a JavaScript Promise

A registered function or an exposed method can return a Promise in an asynchronous
session. The engine must support WebAssembly JavaScript Promise Integration (JSPI).
Save this program as `input.mjs` in the repository root and run
`printf 'Ada\n' | node input.mjs`.
The routine waits for the end of standard input and returns `Hello, Ada`.

```js
import { text } from "node:stream/consumers";
import { loadCorrexxt } from "./target/npm/index.js";

const rx = await loadCorrexxt({ async: true });
try {
  rx.register("guest", async () => (await text(process.stdin)).trim());
  console.log(await rx.runRexx("return 'Hello,' guest()"));
} finally {
  await rx.destroy();
}
```

Only the Rexx activity that called `guest` waits for the Promise. Other activities
in the interpreter can run. JavaScript still enters the session one call at a
time. Await routine creation, calls, message sends and shutdown.

A rejected Promise raises Rexx syntax error 40.1. To stop waiting for all pending
Promises, call `rx.cancelPending()`. The host must cancel the underlying work
separately. See [Await a host operation](../js/README.md#await-a-host-operation)
for the full calling conventions.

## C++ interpreter instance

The ooRexx native API also lets a host keep objects across calls. Here the host
registers a package called `form` when it creates the interpreter. The
`::REQUIRES` directive makes the package's `guest` routine visible to the Rexx code.
The thread context compiles the routine, calls it and sends the message.

```cpp
#include <cstdio>
#include <oorexxapi.h>

RexxRoutine0(RexxStringObject, guest) {
    return context->String("Ada");
}

static RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(guest, guest),
    REXX_LAST_ROUTINE()
};
static RexxPackageEntry package = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "form", "1.0",
    nullptr, nullptr, routines, nullptr
};

int main() {
    RexxLibraryPackage library = {"form", &package};
    RexxOption options[2] = {};
    options[0].optionName = REGISTER_LIBRARY;
    options[0].option = static_cast<POINTER>(&library);

    RexxInstance *instance;
    RexxThreadContext *rx;
    if (!RexxCreateInterpreter(&instance, &rx, options))
        return 1;

    const char source[] = "return .array~of('Hello,' guest())\n::requires 'form' library";
    auto routine = rx->NewRoutine("greetings", source, sizeof(source) - 1);
    auto greetings = routine ? rx->CallRoutine(routine, nullptr) : NULLOBJECT;
    auto text = greetings ? rx->SendMessage1(greetings, "AT", rx->WholeNumber(1)) : NULLOBJECT;
    const char *line = text ? rx->CString(text) : nullptr;
    bool ok = line && !rx->CheckCondition();
    if (ok)
        std::puts(line);
    instance->Terminate();
    return ok ? 0 : 1;
}
```

Save this program as `hello.cpp`. On Linux or macOS, set `SDK` to the absolute path
of the [unpacked archive](#sdk-from-a-release-archive) and run the commands below.
The host reads the greeting before terminating the instance because the interpreter
owns the returned string. The [native API design](design/native-api.md#handles-and-lifetimes)
explains when to request a global reference.

```sh
c++ -std=c++11 hello.cpp -o hello -I "$SDK/include" -L "$SDK/lib" -lrexx -lrexxapi \
    -Wl,-rpath,"$SDK/lib"
./hello
```

## WebAssembly

The [playground](https://antiguru.github.io/correxxt/playground/) runs Rexx in your browser.
You can use the same interpreter in your own page.
The interpreter uses the WebAssembly System Interface (WASI) to read files and write
output. The JavaScript module answers those calls using files in memory and functions
you supply.

Create a directory called `hello` and save the tutorial's
[`correxxt.wasm`](https://antiguru.github.io/correxxt/tutorial/main/correxxt.wasm),
[`wasi.js`](https://antiguru.github.io/correxxt/tutorial/main/wasi.js) and
[`THIRD-PARTY-NOTICES.txt`](https://antiguru.github.io/correxxt/tutorial/main/THIRD-PARTY-NOTICES.txt)
there. Take all three files from the same version. You can also
[build them from source](#build-the-browser-module).

Save this page as `hello/index.html`. It runs the [command-line example](running.md#run-a-program)
with `Ada Lovelace` as its argument. The path in `args` names the file in `files`.
You can change the program or the argument without rebuilding the interpreter.

```html
<!doctype html>
<meta charset="utf-8">
<title>Rexx in a browser</title>
<pre id="output"></pre>
<script type="module">
  import { Wasi } from "./wasi.js";

  const module = await WebAssembly.compileStreaming(fetch("./correxxt.wasm"));
  const output = document.querySelector("#output");
  const decoder = new TextDecoder();
  const wasi = new Wasi({
    args: ["rexx", "/hello.rex", "Ada Lovelace"],
    files: {
      "/hello.rex": `parse arg name
if name = '' then name = 'Ada'
say 'Hello,' name`,
    },
    readInput: () => null,
    write(stream, bytes) {
      output.append(decoder.decode(bytes, { stream: true }));
    },
  });
  const status = await wasi.run(module);
  output.append(decoder.decode(), "Exit status: " + status);
</script>
```

Serve the directory over HTTP with a server that sends `.wasm` files as `application/wasm`.
For example, run the following command from the directory containing `hello` and open
`http://127.0.0.1:8000/` in your browser.

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory hello
```

You should see `Hello, Ada Lovelace` followed by `Exit status: 0`.
Remove the last argument from `args` and reload. The program now uses its default name,
just as it does when you [run the Rexx part in the playground](https://antiguru.github.io/correxxt/playground/#program=parse%20arg%20name%0Aif%20name%20%3D%20%27%27%20then%20name%20%3D%20%27Ada%27%0Asay%20%27Hello%2C%27%20name).

The page displays both standard output (stream 1) and standard error (stream 2).
Returning `null` from `readInput` tells the interpreter that it has reached the end of input.
For an interactive page, [run each program in a worker](design/tutorial.md#the-interpreter-in-the-pages)
so the reader can stop it even during an endless loop. Use a native host for programs
that [run shell commands, open sockets or load native libraries](design/architecture.md#webassembly).

### Build the browser module

The tutorial on `main` reuses its last build until the tutorial or the browser launcher
changes. To try a change to the interpreter itself, run the following commands from
the root of a [source checkout](running.md#from-source). They put the same three files
in `hello` for the page above.

```sh
rustup target add wasm32-wasip1
cargo build --locked --profile wasm -p correxxt-browser --target wasm32-wasip1
mkdir -p hello
cp target/wasm32-wasip1/wasm/correxxt-browser.wasm hello/correxxt.wasm
cp tutorial/page/wasi.js hello/
python3 scripts/third_party_notices.py --target wasm32-wasip1 --out "$PWD/hello/THIRD-PARTY-NOTICES.txt"
```

## C and C++

The SDK supplies the headers and libraries for a native host.
You can [use an unpacked archive](#sdk-from-a-release-archive) or
[install the Debian development package](#debian-sdk).
Both routes use the same pair of files from [`docs/sdk/`](sdk).
The release checks build the example against each distribution.

### The SDK example

Save the following as `host.c`. The host calls `RexxStart` with one argument, the three
bytes of `Ada`. It checks the status and result pointer before printing the returned bytes.
The host then frees the result with `RexxFreeMemory`.

```c
#include <stdio.h>
#include <rexx.h>

int main(void)
{
    CONSTRXSTRING arg = {3, "Ada"};
    RXSTRING result = {0, NULL};
    short rc = 0;
    int status = RexxStart(1, &arg, "host.rex", NULL, NULL, RXCOMMAND,
                           NULL, &rc, &result);
    if (status != 0 || result.strptr == NULL)
        return 1;
    printf("%.*s\n", (int)result.strlength, result.strptr);
    RexxFreeMemory(result.strptr);
    return 0;
}
```

Save `host.rex` beside it.

```rexx
parse arg name
return 'Hello,' name
```

[Run the Rexx part in the playground](https://antiguru.github.io/correxxt/playground/#program=say%20hello%28%27Ada%27%29%0Aexit%0A%0Ahello%3A%0A%20%20parse%20arg%20name%0A%20%20return%20%27Hello%2C%27%20name).
The playground uses a Rexx caller to pass `Ada` and print the result.
Try changing `RETURN` to return a different greeting. To exercise `RexxStart` itself,
compile the C host locally.

Build and run the host from the directory containing both files so that `RexxStart` finds
`host.rex`. Each set of commands below should print `Hello, Ada`.
A C++ host can include `<oorexxapi.h>` and link the same libraries with a C++ compiler.
The [C and C++ reference](https://antiguru.github.io/correxxt/capi/) documents both interfaces.

## SDK from a release archive

Set `SDK` to the absolute path of the unpacked archive, replacing the example paths below.
The headers live in `include/` on every platform. Linux and macOS load shared libraries
from `lib/`. On Windows, the linker uses the MSVC import libraries in `lib/` and the
running program needs the DLLs in `bin/`.

### Linux and macOS

```sh
SDK=$HOME/correxxt-v0.1.0-x86_64-unknown-linux-gnu
cc host.c -o host -I "$SDK/include" -L "$SDK/lib" -lrexx -lrexxapi \
    -Wl,-rpath,"$SDK/lib"
./host
```

The linker records the archive's library directory in the executable.
If you move the host to another machine, use the path the libraries will have there.
Without `-Wl,-rpath`, set `LD_LIBRARY_PATH` on Linux or `DYLD_LIBRARY_PATH` on macOS
to that directory when you run the host.
An installed ooRexx can supply libraries with the same names, such as `librexx.so.4`,
so check the paths with `ldd ./host` on Linux or `DYLD_PRINT_LIBRARIES=1 ./host` on macOS.

### Windows

In a Developer Command Prompt for Visual Studio, build the host with `cl`.
Put the archive's `bin` directory first on `PATH` for that session.
Windows also searches beside `host.exe`, so check for stale DLLs there.
To distribute the host with its libraries, copy the DLLs from `bin` beside the executable.

```bat
set SDK=%USERPROFILE%\correxxt-v0.1.0-x86_64-pc-windows-msvc
cl /nologo host.c /I "%SDK%\include" "%SDK%\lib\rexx.lib" ^
    "%SDK%\lib\rexxapi.lib"
set PATH=%SDK%\bin;%PATH%
host.exe
```

## Debian SDK

Download `correxxt` and `correxxt-dev` from the same release and follow the
[checksum and installation instructions](downloads.md#debian-package-download).
The runtime **replaces the `oorexx` package**, which includes its own SDK.
The development package requires the exact Debian version of the runtime, including its
package revision. If you built an older, unsplit package locally, first reinstall the new
runtime with `apt install --reinstall` and its local filename.

The runtime contains the versioned shared libraries. The development package adds the
headers under `/usr/include` and the linker symlinks in `/usr/lib`.
Removing it leaves the runtime and already linked programs usable.
With both packages installed, build the [example](#the-sdk-example) without any additional
search paths.

```sh
sudo apt install gcc g++ libc6-dev
cc host.c -o host -lrexx -lrexxapi
./host
```

## More than one interpreter

Each interpreter owns its objects and its [`.environment`](../spec/src/deviations.md#85-environment-per-interpreter).
Two instances can store different values under the same name there. In ooRexx they
share that directory. Separate instances still share a process and its permissions.
Keep a native handle with the instance that created it.
The [handle lifetime rules](design/native-api.md#handles-and-lifetimes) also limit how long
a reference survives within an instance. If your host calls Rexx from several threads, see
[attached threads](design/native-api.md#attached-threads).

On Unix a host can fork while other threads run Rexx and run programs in the child.
The interpreter manages its own threads, but a lock held by a host thread at the fork can
stay locked in the child, including a lock inside the C library.
A fork can also wait while a program finishes flushing a C stream.
On Linux, if the pipe is full, the fork can wait until the reader consumes data.
