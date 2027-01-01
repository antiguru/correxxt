# correxxt

correxxt is an interpreter for Open Object Rexx (ooRexx) programs, written in Rust.
You can run a script from the command line, call a Rexx routine from another language
or run it in a browser. [Try this program in the playground](https://antiguru.github.io/correxxt/playground/#program=name%20%3D%20%27Ada%27%0Asay%20%27Hello%2C%27%20name).
Press **Run** to see `Hello, Ada`, then change the name and run it again.

```rexx
name = 'Ada'
say 'Hello,' name
```

## Run a script

[Download a release](https://github.com/antiguru/correxxt/releases) and follow the
[installation instructions](https://antiguru.github.io/correxxt/docs/main/downloads.html)
for your system. If a release is unavailable, [build from source](https://antiguru.github.io/correxxt/docs/main/running.html#from-source).
Keep the executable with its libraries. Use an archive to try correxxt alongside
ooRexx, since the Debian package replaces an installed `oorexx` package.

Save the program as `hello.rex`. Use the full path to `rexx` if you have several
interpreters installed. Check that the banner starts with `correxxt` before you
run the file. Local scripts have the permissions of the interpreter process, so
run only programs you trust.

```sh
rexx -v
rexx hello.rex
```

## Call Rexx from an application

A host can supply the name and use the greeting as a value. This Rust example
passes `Ada` as the argument to a fresh interpreter. The script uses `RETURN` so
the application can read the result without capturing printed output.

```rust
use correxxt::{Invocation, run_program};

let source = b"parse arg name\nreturn 'Hello,' name".to_vec();
let input = Invocation::with_argument(b"Ada".to_vec());
let run = run_program("hello.rex", source, input);
assert_eq!(run.error, None);
assert_eq!(run.result.as_deref(), Some(&b"Hello, Ada"[..]));
assert!(run.stdout.is_empty());
```

For repeated calls, keep a session and send messages to the objects it returns.
The [embedding guide](https://antiguru.github.io/correxxt/docs/main/embedding.html)
shows how Rust, JavaScript and C++ hosts supply a function that Rexx can call.
It also shows how a C application can run a file with `RexxStart`.

## Will my ooRexx program work?

The goal is to match ooRexx's output and exit status byte for byte wherever the
[language specification](https://antiguru.github.io/correxxt/spec/main/) defines
the behaviour, subject to [documented differences](https://antiguru.github.io/correxxt/spec/main/deviations.html).
The reference is ooRexx at SVN revision 14476 of its 5.3.0 release branch, run on Linux.
The [nightly comparison](https://antiguru.github.io/correxxt/conformance/) runs
ooTest and a corpus of programs on Linux x86-64 and reports failures and exclusions.
[Coverage varies by platform](https://antiguru.github.io/correxxt/docs/main/platforms.html).
Before switching, [compare your own program](https://antiguru.github.io/correxxt/docs/main/migration.html)
on both interpreters.

## Where to start

* [Learn Rexx in the browser](https://antiguru.github.io/correxxt/tutorial/).
* [Read the guide](https://antiguru.github.io/correxxt/docs/). The links above to
  `docs/main/` and `spec/main/` describe current development and may include changes not
  in a release. For a specific release, replace `<tag>` in
  `https://antiguru.github.io/correxxt/docs/<tag>/` with its tag, including the `v`.
* [Explore the interpreter](https://antiguru.github.io/correxxt/docs/main/design/architecture.html)
  or [contribute a change](https://github.com/antiguru/correxxt/blob/main/CONTRIBUTING.md).

correxxt is an independent project unaffiliated with the Rexx Language Association
or the ooRexx project.

## License

MIT OR Apache-2.0, apart from the REXXCPS benchmark in `bench/rexxcps/`, which
has its own licence beside it and is in no binary or package. To our knowledge,
correxxt contains no ooRexx code apart from that benchmark. `NOTICE` says which
facts it takes from ooRexx, such as class names, error numbers and the C
interface.

The release archives and the Debian package also hold `THIRD-PARTY-NOTICES.txt`,
the licences of the Rust crates and the Rust standard library built into them.
