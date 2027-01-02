# Using correxxt

correxxt is an interpreter for Open Object Rexx (ooRexx) programs. Its goal is to run your
existing source and produce the same output and exit status as ooRexx.
[Run this program in the playground](https://antiguru.github.io/correxxt/playground/#program=name%20%3D%20%27Ada%27%0Asay%20%27Hello%2C%27%20name)
to try it without installing anything. Press **Run** to see `Hello, Ada`, then change
the name and run it again.

```rexx
name = 'Ada'
say 'Hello,' name
```

## Why another interpreter?

If you already run Rexx scripts from a shell, you can keep using the same `rexx` command.
The difference is easier to see when you want to run a script inside another program.
A [Rust application](embedding.md#rust) can pass the source as bytes and collect the result,
standard output and errors separately. A [JavaScript application](embedding.md#javascript)
can keep a Rexx object and send it messages when a form changes. The
[Rexx tutorial](https://antiguru.github.io/correxxt/tutorial/) uses the
[WebAssembly command](embedding.md#webassembly) to run each lesson in your browser.

The choice of interpreter can also affect how programs work together. In ooRexx two
interpreters in one process can exchange an object through `.environment`.
In correxxt [each interpreter has its own `.environment`](../spec/src/deviations.md#85-environment-per-interpreter),
so one program can change it without affecting the other.
If your application relies on sharing it, one option is to pass the data through the host.

## What does it take to try my program?

The playground keeps files in memory for one run. If your program runs commands,
opens sockets or loads a native library, [run it locally](running.md) instead.
You can unpack a release archive alongside ooRexx and run both interpreters by their full paths.
Keep the source even if you normally distribute compiled programs, since each interpreter reads
its own image format.

<!-- Keep bookmarks into the original guide beside the links to the corresponding chapters. -->

| Task | Where to start |
| --- | --- |
| <a id="install"></a><a id="from-source"></a><a id="the-jit-unstable"></a>Choose a build | [Install](running.md#install), [build from source](running.md#from-source) or [try the JIT](running.md#the-jit-unstable) |
| <a id="run-a-program"></a><a id="a-program-in-two-files"></a>Run a script | [Pass an argument](running.md#run-a-program) or [load a routine from a second file](running.md#a-program-in-two-files) |
| <a id="known-limits"></a>Check a dependency | [Supported systems and bundled packages](platforms.md) |
| <a id="differences-to-check-when-moving-from-oorexx"></a>Test an existing application | [Compare a run with ooRexx](migration.md) |
| <a id="the-sdk-example"></a><a id="debian-sdk"></a><a id="sdk-from-a-release-archive"></a><a id="linux-and-macos"></a><a id="windows"></a>Call Rexx from a host | [Rust](embedding.md#rust), [JavaScript](embedding.md#javascript), [C](embedding.md#the-sdk-example), [C++](embedding.md#c-interpreter-instance) or [the browser command](embedding.md#webassembly) |
| Call Rust from Rexx | [Register a function in a session](embedding.md#call-a-rust-function-from-rexx) or [export a native library](embedding.md#load-a-rust-package-from-rexx) |
| Use JavaScript from Rexx | [Handle a button click](embedding.md#handle-a-button-click-in-rexx) or [wait for a Promise](embedding.md#wait-for-a-javascript-promise) |
| <a id="output-memory-and-the-shared-service"></a>Configure the interpreter | [Output, memory and shared queues](runtime.md) |
| <a id="what-stays-the-same-between-releases"></a>Upgrade an installation | [Compatibility between releases](compatibility.md) and [implementation limits](implementation-limits.md) |

## How close is the match?

The [specification](../spec/src/introduction.md) defines the expected behaviour and the
[deviation list](../spec/src/deviations.md) records deliberate differences from ooRexx.
The project runs ooRexx's test suite and a collection of programs on both interpreters.
The nightly [conformance summary](https://antiguru.github.io/correxxt/conformance/) identifies the builds
and reports the results on Linux x86-64. Check the exclusions as well as the failures for features
you use. A passing test for a library tells you only about the calls and inputs it exercised.

For your application, [compare the two runs](migration.md#compare-the-two-runs) on the same
input and check the files they produce. If you find an unexplained difference, a short program
that shows it gives a contributor a starting point for a [regression test](design/testing.md#the-differential-corpus).
[Developing correxxt](developing.md) explains how to run that test.
[Architecture](design/architecture.md) follows a program from its source to the instructions the
interpreter executes.
