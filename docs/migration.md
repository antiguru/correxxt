# Moving from ooRexx

Start with one program whose result you know. Choose an input that exercises a dependency
you care about, such as a required package or a native routine. Keep ooRexx installed and
use a correxxt [archive or source build](running.md#install) alongside it.
That lets you change one thing at a time and repeat either run.

## Check the dependencies

Use the original Rexx source for both runs. The interpreters reject each other's compiled
images, and correxxt has its own format for [saved macros](design/rxapi.md#macrospace).
Check the [package list](platforms.md#packages) for every `::REQUIRES` and the
[search order](running.md#a-program-in-two-files) for files with the same name.
For a native host, also [check which library it loads](embedding.md#linux-and-macos).

A program that puts work on a named queue needs another program to take it off.
The two interpreters have separate [API services](runtime.md#shared-queues-and-registrations),
even when you run them as the same user. Move the producer and consumer together.
The same applies to programs that share registrations or macros.

## Compare the two runs

First run a program with no external effects. The following example uses
[`hello.rex`](running.md#run-a-program) in a fresh directory on Linux or macOS.
Set the first two variables to the full paths of the two commands. Check the banners before
capturing output, since [`PARSE VERSION`](../spec/src/deviations.md#96-version-and-library-banners)
reports the same language level, 6.07, on correxxt and the ooRexx version it follows.

```sh
oo=/path/to/oorexx/bin/rexx
cx=/path/to/correxxt/bin/rexx
"$oo" -v
"$cx" -v

"$oo" hello.rex Ada >oo.out 2>oo.err
echo "$?" >oo.status
"$cx" hello.rex Ada >cx.out 2>cx.err
echo "$?" >cx.status

diff -u oo.out cx.out
diff -u oo.err cx.err
diff -u oo.status cx.status
```

For this example both output files should contain `Hello, Ada`, both error files should
be empty and both status files should contain `0`. The three comparisons should print
nothing. Keep the streams separate because [buffering](runtime.md#output) can change their
order in a combined log. For a second check, remove `greet.rex` from the
[two-file example](running.md#a-program-in-two-files) and compare the error numbers.

For your application, give each run a fresh copy of its inputs and the same working
directory path. Capture the logs outside that directory if the program lists its contents.
Compare any files the program writes before restoring the original inputs.
If several activities can produce different valid results, repeat the runs and check which
outcomes the [concurrency rules](../spec/src/concurrency/locks.md) allow.

## Interpret a difference

The [specification](../spec/src/introduction.md#authority) defines the result that correxxt
must give. A [numbered deviation](../spec/src/deviations.md) explains a deliberate difference
from ooRexx. Some details, such as the wording of an error, can vary even between conforming
runs. These examples show how to tell the cases apart.

| Observation | What to check |
| --- | --- |
| Both runs report `43.901` with different text | Compare the code and subcode. The [wording](../spec/src/conventions.md#errors-and-results) can differ. Check the file name and search path to fix the failed lookup. |
| A report lists keys in a different order | correxxt visits [hash collections in insertion order](../spec/src/deviations.md#33-hash-iteration-order). Replacing an item preserves its position. Removing and reinserting it puts it last. Sort the keys if the report requires a particular order. |
| An old instance calls a new method | Existing objects [follow changes to their class](../spec/src/deviations.md#110-instances-follow-every-change-to-their-class), including `define` and `delete`. Check when the program changes the class. |
| A second interpreter cannot find an object | Each instance has [its own objects and `.environment`](../spec/src/deviations.md#85-environment-per-interpreter). Keep native handles with the instance that returned them. |

If a difference remains unexplained, reduce the program until removing another clause makes
the difference disappear. Check that the reduced case still fails with the same inputs and
library paths. Include the program, both version banners, the operating system and the three
results in a [bug report](https://github.com/antiguru/correxxt/issues).
For a case that depends on scheduling, include the outcomes you saw across runs.
