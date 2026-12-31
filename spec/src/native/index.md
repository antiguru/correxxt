---
element: "Native libraries"
kind: chapter
rexxref: "Directives > ::REQUIRES; Directives > ::ROUTINE"
---

# Native libraries

This chapter specifies what a Rexx program sees of code that is not written in
Rexx: the routines and methods of a native library, the classic functions that
RXFUNCADD registers, and the threads such code starts. The library is written
against the interpreter's public C interface; this chapter states only what a
program can observe of it, so every rule has a Rexx side.

The pages of this chapter are:

* [Loading](loading.md): how a library provides its routines and methods, what
  loading it does and how often, how a declaration finds an entry in it, and
  how the classic functions of a library without a package are registered and
  called.
* [Native routines and methods](calls.md): how arguments are converted and
  results written, how native code raises errors and conditions, and what it
  sees of its caller and, for a method, of its object.
* [Threads and halting](threads.md): threads that native code starts and
  attaches, what program end does with them, the one interpreter instance
  every activity is given, and halting activities from native code.
* [Command handlers](handlers.md): a command environment that native code
  adds, and how its handler's answers and conditions reach the program.
* [The header files](header.md): the files a library is compiled against,
  their types and constants, and the macros that declare a library's
  routines, methods and tables.

What a library's name means, and where the file is searched for, is [the
library rule](r:env.search.library). The directives that name a library are
[`::REQUIRES ... LIBRARY`](r:dir.requires.library),
[`::ROUTINE ... EXTERNAL`](r:dir.routine.external) and
[`::METHOD ... EXTERNAL`](r:dir.method.external), and the functions that
register one are [RXFUNCADD](../builtins/rxfuncadd.md),
[RXFUNCQUERY](../builtins/rxfuncquery.md) and
[RXFUNCDROP](../builtins/rxfuncdrop.md). Those pages state what they say
without a library of the chapter's own; this chapter adds what needs one.

## The fixture libraries

The examples of this chapter call small libraries that come with this book,
`specfixture`, `specclassic`, `specnewer`, `specraising` and `speccalling`.
Their source is the file `spec/fixture/specfixture.cpp`, written against the
public interface only, and the runner of the examples compiles it and puts the
directory of the libraries on the search path of the loader, so a program finds
them by name, as it would
find any library installed on the host. No entry keeps anything from one call
to the next.

`specfixture` has a package entry, which provides these routines:

| Routine | Arguments | Answers |
| --- | --- | --- |
| `FxHello` | none | `hello from specfixture` |
| `FxEcho` | any object | the object itself |
| `FxString` | a string | the same string |
| `FxAdd` | two 32-bit integers | their sum |
| `FxPositive` | a positive whole number | the number |
| `FxNonNegative` | a nonnegative whole number | the number |
| `FxDouble` | a binary floating-point number | the number |
| `FxLogical` | a logical value | the value |
| `FxItems` | an Array | the number of its items |
| `FxIsString` | any object | what `IsString` answers for the object, `1` or `0` |
| `FxOptional` | an optional 32-bit integer | the number, or `omitted` |
| `FxArgs` | any arguments | the size of the argument list and the number of arguments given |
| `FxName` | none | the name it was called by |
| `FxNothing` | none | no result |
| `FxRaise` | a message | raises `SYNTAX 40.900` with it, sets the caller's variable `AFTER` to `ran on`, and answers `returned` |
| `FxRaiseNumber` | an error number, written as the major number times 1000 plus the minor | raises that `SYNTAX` error with no substitutions, and answers `returned` |
| `FxCondition` | a name, a description and an object | raises the condition of that name with them, and answers `returned` |
| `FxConditionObject` | a condition directory | raises the condition the directory describes, and answers `returned` |
| `FxSend` | an object and a message name | sends the message and answers its result, `no result`, or `condition` and the code of a condition the message raised, which it clears |
| `FxSendEntry` | an object, a message name and an entry name | sends the message and answers that entry of the condition the message raised, or `(none)` if the condition has no such entry, and clears the condition; answers `no condition` if the message raised none |
| `FxDiscard` | an object and a message name | sends the message and answers its result, `no result`, or `cleared` for a condition the message raised, which it clears without reading |
| `FxConditionCode` | a condition directory | raises the condition described by the directory |
| `FxThrow` | an optional condition name, RC, description and additional object | throws the condition with them; the call does not return, and the caller's variable `AFTER` is never set |
| `FxThrowObject` | a condition directory | throws the condition described by the directory, sets the caller's variable `AFTER` to `ran on`, and answers `returned` |
| `FxThrowObjectRaise` | a condition directory | throws the condition the directory describes, then raises `SYNTAX 40.900` with the message `after`, and answers `returned` |
| `FxSendKeep` | an object and a message name | sends the message, sets the caller's variable `SEEN` to the `THROWN` entry of the condition the message left pending, or to `none`, and answers `returned`, leaving the condition pending |
| `FxConditionRc` | a condition directory, `raise` or `throw`, and optionally an entry name | raises the condition the directory describes, or throws it where the second argument is `throw`, sets the caller's variable `SEEN` to the entry the third argument names, `RC` where it is omitted, of the condition `GetConditionInfo` then gives, or to `none`, and answers `returned` |
| `FxConditionPut` | a condition name, an entry name and optionally a value | raises the condition with the description `described` and the result `res`, or `SYNTAX 40.1` for the name `SYNTAX`, puts the value into that entry of the object `GetConditionInfo` then gives, or removes the entry where there is no value, and answers `returned` |
| `FxNewArray` | a size | the Array that `NewArray` makes for that size |
| `FxCallRoutine` | a Routine and an Array | calls the routine with the items of the Array through `CallRoutine` and answers its result, `no result`, or `condition` and the code of a condition it raised, which it clears |
| `FxStillLives` | an object, a second object and a logical value | sends `NEW` to the first object, releases its reference to the answer where the value is `1`, sends `RUN` to the second object, and answers whether the answer to `NEW` still lives |
| `FxSetVar`, `FxGetVar`, `FxDropVar` | a variable name, and for `FxSetVar` a value | set, get (or `(unset)`) and drop a variable of the caller |
| `FxNumeric` | none | the caller's `DIGITS`, `FUZZ` and `FORM` |
| `FxOnThread` | an object and a message name | starts a thread that attaches to the interpreter, sends the message to the object and detaches; answers `1` at once |
| `FxOnThreadIdle` | an object, a message name and a number of seconds | as `FxOnThread`, but after the message the thread stays attached, sending nothing, for that many seconds before it detaches |
| `FxOnThreadJoin` | an object and a message name | as `FxOnThread`, but waits for the thread to exit before answering `1` |
| `FxInstance` | none | the interpreter instance the calling activity is given, written as an address |
| `FxHaltAll` | none | asks the interpreter to halt every activity |
| `FxHaltThis` | none | asks the interpreter to halt the calling activity |
| `FxInterrupt` | a number of milliseconds | sends SIGINT to its own process and answers `0` that many milliseconds later |
| `FxAddHandler` | a name | adds the fixture's command handler as the environment of that name: the command `rc N` answers `N`, `text S` answers `S`, `none` answers nothing, `interrupt N` sends SIGINT to its own process and answers `0` after `N` milliseconds, `error N` and `failure N` raise that condition with the return code `N`, `var S` sets the program's variable `CMDVAR` to `S` and answers `0`, `address` answers the environment's name, `throw NAME` throws the condition `NAME` with the description `from the handler`, `object NAME` raises a condition from the Directory that is the entry `NAME` of `.local`, and any other command raises FAILURE with `-1` |
| `FxAddWriter` | a name | adds a command handler that takes redirections as the environment of that name. It works through the words of the command and answers `5`: `out=S` and `err=S` write the line `S` to the command's output and error, `buffer=S` writes `S` to the output with a line end for each `/`, `raise=NAME` raises the condition `NAME`, `clear` clears the condition that the handler holds, and `see` sends `SEE` to the entry `TARGET` of `.local` |
| `FxTwin`, `FXTWIN` | none | `first row` and `second row`: two rows whose names differ only in case |
| `FxClassicJoin`, `FxClassicFail`, `FxClassicNone`, `FxClassicInterrupt` | strings | the classic functions below, as rows of the package |

and these methods:

| Method | Arguments | Answers |
| --- | --- | --- |
| `FxSelf` | none | the receiver |
| `FxMessage` | none | the name of the message |
| `GetFxPartial` | none | records a call in `SPECFIXTURE.ATTRIBUTE.GET` in `.local` and answers `getter ran`. The fixture has no matching setter |
| `FxScope` | none | the class that defines the method |
| `FxObjSet`, `FxObjGet` | a variable name, and for `FxObjSet` a value | set and get (or `(unset)`) an object variable of the method's scope |
| `FxSteps` | a string of steps, a variable name, an object and a message name | does what each character of the string says, `s` sends the message to the object, `v` gets the object variable of that name, `+` asks for [the lock](calls.md) of the method's scope and `-` gives it up; answers `done` |
| `FxMethodRaise` | a message | raises `SYNTAX 93.900` with it, and answers `returned` |
| `FxMethodThrow` | a condition name | throws the condition; the call does not return |
| `FxMethodInterrupt` | a number of milliseconds | as `FxInterrupt` |

A loader runs when the library is loaded, and adds 1 to the entry
`SPECFIXTURE.LOADS` of `.local`, which it creates with the value 1.

`specclassic` has no package entry. It exports classic functions only:
`FxClassicJoin` answers the name it was called by, a colon, the number of its
arguments, a colon, and its arguments separated by commas, with an omitted
argument written `()`; `FXCLASSICUPPER` is the same function under a name in
capitals; `FxClassicFail` refuses every call; `FxClassicNone` answers no
result; and `FxClassicInterrupt` does as `FxInterrupt`.

`specnewer` has a package entry that asks for an interpreter newer than any
there is, with the one routine `FxNewer`. Its loader would set
`SPECNEWER.LOADED` in `.local`.

`specraising` has a package entry whose loader raises `SYNTAX 93.900` with the
message `raising loader`, and whose one routine is the classic function
`FxClassicJoin`, as `specclassic`'s.

`speccalling` has a package entry whose loader calls two library routines
through `CallRoutine`, each with one argument: `RxCalcSqrt` of `rxmath` with
`2`, and `SysStemSort` with the stem name `x.`. It leaves each answer, or the
number of the error the call raised, in the entries `SPECCALLING.SQRT` and
`SPECCALLING.STEM` of `.local`. Its one routine is `FxClassicJoin` as well.
