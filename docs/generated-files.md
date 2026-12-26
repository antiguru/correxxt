# Generated files

Some checked-in files are derived from ooRexx, from its documentation or from correxxt's own Rust
definitions. A regular build reads them and never the pinned sources. The table names each file and
the section that says how to change it, and it includes the hand-written tables that belong with
them. Regenerating a file from ooRexx needs [ooRexx's sources](developing.md#add-oorexx).
[`corpus/README.md`](../corpus/README.md) describes the rest of the corpus.

| File | Comes from | How to change it |
|---|---|---|
| `errors.tsv` and `builtins.txt` in `src/inventory/data/` | the pinned ooRexx | [regenerate](#error-codes-and-builtin-names) |
| `src/inventory/messages/<major>.tsv` | written by hand | [edit](#error-message-texts) |
| `src/classes/data/builtin-classes.tsv` | written by hand | [edit](#built-in-classes) |
| `corpus/docs/` | the pinned documentation and ooRexx | [regenerate](#tables-from-the-documentation) |
| parts of `include/` | the Rust definitions in `correxxt-api` | [regenerate](#c-and-c-headers) |
| `src/parse/tests/sourceline_oracle/` | runs of ooRexx | [record again](#recorded-source-lines) |

## Error codes and builtin names

The crate `correxxt-inventory` reads both tables from its `data/` directory. After a bump of
`third_party/ooRexx`, regenerate them and commit the result:

```sh
REXX_UPSTREAM=$PWD/third_party/ooRexx cargo run -p correxxt-upstream -- write
```

With `check` in place of `write`, the command regenerates in memory and exits non-zero, printing the
differing rows, when a checked-in file differs. The `upstream interface` CI job runs it, so a bump
without regeneration and a hand-edited row both fail.

### correxxt's own messages

`errors.tsv` ends with correxxt's own messages, codes that the pinned catalogue does not have. To
add one, add it to `OWN_MESSAGES` in `src/upstream/src/errors.rs` and regenerate the table. Each has
message number 0 and is not found by `RexxGetErrorMessage` or `SysGetMessage`.

## Error message texts

A message's text is not generated, because it must be correxxt's own. It is in
`src/inventory/messages/<major>.tsv`, written to the style sheet `STYLE.md` beside it and to the
[clean-room rule for these texts](developing.md#error-message-texts). The build requires a text for
every row of `errors.tsv`, with only the inserts the row renders. So when a regenerated table gains
a message, the build fails until the message has its text.

## Built-in classes

`src/classes/data/builtin-classes.tsv` holds what ooRexx's classes answer when a program asks them
for their methods, and which class's function a method runs. After a bump of ooRexx, three programs
of `corpus/differential.txt` show where the classes answer differently: `builtin_class_names.rex`,
`builtin_class_own_methods.rex` and `builtin_class_object_methods.rex`. Change the rows until they
agree.

* A new method also needs its function in the list in `src/correxxt/src/dispatch.rs`.
* A new class shows in the last line of the first program, which names all classes in
  `.environment`. Add the class to `builtin` in the three programs too.

## Tables from the documentation

The files in `corpus/docs/` come from `oodocs`. `directive-options.txt` also comes from the
submodule's `parser/DirectiveParser.cpp`, so regenerating them needs the submodule. A regular build
and test run do not.

```sh
cargo run -p correxxt-extract --bin rexx-extract-docs -- --oodocs oodocs --interpreter third_party/ooRexx/interpreter --out corpus/docs
```

## C and C++ headers

The headers in `include/` have sections that a test renders from Rust. Do not edit those sections by
hand. After a change to the Rust definitions in `correxxt-api` (`layout.rs`, `constants.rs`,
`exports.rs`), rewrite them and read the diff:

```sh
REXX_HEADERS_REFRESH=1 cargo test -p correxxt-api --test headers
```

Without the switch the same test fails when a header differs from what the definitions render.

### Comparison with ooRexx's headers

`include/` declares the names of ooRexx's headers and no others, apart from listed exceptions
([Decisions](design/decisions.md#licence-and-sources)), so the `upstream interface` CI job compares
`include/` with the pinned `api/` headers. Two tests do it, with `REXX_UPSTREAM` set:

* The ABI dump, `src/api/tests/abi_dump.rs` (its tests `..._upstream_headers_...`), is compiled
  against `api/`.
* The name comparison, `src/api/tests/names_diff.rs`: every declared name is diffed both ways, and
  so is the list of headers. A difference fails unless `exceptions` in the test lists it with its
  reason. The test needs `clang` and `clang++`, which the CI image has.

The second test reads each header of both trees twice, as C++17 and as C11, so what sits under
`#ifndef __cplusplus` is compared too. It compares:

* macros, from the preprocessor, with their expansion: a changed value or body differs, and two
  spellings of one value do not
* types, fields, functions and C++ methods, from clang's syntax tree: a function with its full
  signature, storage class, `inline` and default arguments, and a member of an anonymous record
  with the position of that record

Types are compared with typedef names resolved. So a typedef swapped at a use site is caught by the
ABI dump, not by the diff.

## Recorded source lines

After you edit a `corpus/lang/*.rex` program, regenerate its recorded source lines. The module
comment of `src/parse/tests/sourceline_oracle.rs` has the procedure.
