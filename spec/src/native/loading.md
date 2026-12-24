---
element: "Loading"
kind: concept
rexxref: "Directives > ::ROUTINE; Functions > Built-in Functions > RXFUNCADD"
deviations: [273]
---

# Loading

A native library provides code in one of two forms. A library with a *package
entry* lists its routines and its methods in two tables, and the interpreter
loads it as a whole. A library without one exports *classic functions*, each
of which is registered by name, one at a time, with
[RXFUNCADD](../builtins/rxfuncadd.md) or a `REGISTERED` declaration. The
examples use [the fixture libraries](index.md#the-fixture-libraries):
`specfixture` has a package entry and `specclassic` has not.

## Libraries with a package entry

r[native.loading.package]
A library with a package entry is loaded by a [`::REQUIRES ...
LIBRARY`](r:dir.requires.library) directive, by the `loadLibrary` method of a
package, by an `EXTERNAL "LIBRARY ..."` declaration of a routine or a method,
or by [RXFUNCADD](r:bif.rxfuncadd.library) of any name it provides. From then
on until the program ends, every routine of its routine table can be called by
its name from every package of the program, by CALL or as a function, in any
case and as a quoted name, as [the search order](r:env.search.order) places
it, and [RXFUNCQUERY](r:bif.rxfuncquery.answer) answers `0` for each. Before
the library is loaded, a call of one of its routines raises `SYNTAX 43.1`.

```rexx
signal on syntax name a
say fxhello()
a: say condition('o')~code
signal off syntax
say rxfuncquery('FxHello') rxfuncquery('FxAdd')
say rxfuncadd('FxHello', 'specfixture')
say rxfuncquery('FxHello') rxfuncquery('FxAdd')
say fxhello()
say FXADD(1, 2) 'FxAdd'(3, 4) 'fxadd'(5, 6)
call fxadd 7, 8
say result
```

```output
43.1
1 1
0
0 0
hello from specfixture
3 7 11
15
```

```rexx
say .context~package~loadLibrary('specfixture')
say fxecho('loaded by loadLibrary')
```

```output
1
loaded by loadLibrary
```

r[native.loading.once]
A library is loaded once in a program. Its package entry's loader, if it has
one, runs when the library is first loaded, before any of its routines can be
called and, for a [`::REQUIRES`](r:dir.requires.library) directive, before
the program's first clause. A later directive, `loadLibrary` or RXFUNCADD for
the same library loads nothing and runs nothing: `loadLibrary` answers `1`, and
RXFUNCADD answers `0` for a name the library provides. The fixture's loader
counts its runs in `.local`.

```rexx
say .local~specfixture.loads
say .context~package~loadLibrary('specfixture') .local~specfixture.loads
say rxfuncadd('FxEcho', 'specfixture') .local~specfixture.loads
p = .package~new('n1zqonce', .array~of('::requires "specfixture" LIBRARY'))
say .local~specfixture.loads
::requires 'specfixture' LIBRARY
::requires 'specfixture' LIBRARY
```

```output
1
1 1
0 1
1
```

```rexx
say .local~hasIndex('SPECFIXTURE.LOADS')
say rxfuncadd('FxHello', 'specfixture')
say .local~specfixture.loads
```

```output
0
0
1
```

r[native.loading.version]
A package entry names the oldest interpreter version it works with. A library
whose entry asks for a newer interpreter than the running one is not loaded:
the first attempt to load it raises `SYNTAX 98.982`, whichever of the ways of
[the package rule](r:native.loading.package) makes it. For a `::REQUIRES`
directive of the main program that is before the first clause. After that
refusal the library counts as loaded and provides nothing: a later
`::REQUIRES` directive raises nothing, `loadLibrary` answers `1`, RXFUNCADD
answers `1`, and none of its routines can be called. A later `EXTERNAL`
declaration that tries to bind one of its routines raises `SYNTAX 90.999`.
Whether the refused library's unloader runs when the instance ends is
unspecified, and the loader never runs.

```rexx
say 'not reached'
::requires 'specnewer' LIBRARY
```

```output rc=158
```

```rexx
call try '::routine r external "LIBRARY specnewer FxNewer"'
call try '::requires "specnewer" LIBRARY'
say rxfuncadd('FxNewer', 'specnewer') rxfuncquery('FxNewer')
say .context~package~loadLibrary('specnewer')
say 'loader ran' .local~hasIndex('SPECNEWER.LOADED')
exit
try:
  signal on syntax name e
  p = .package~new('n1zqnewer', .array~of(arg(1)))
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
```

```output
::routine r external "LIBRARY specnewer FxNewer" => 98.982
::requires "specnewer" LIBRARY => ok
1 1
1
loader ran 0
```

```rexx
signal on syntax name refused
p = .package~new('n1zqrequires', .array~of('::requires "specnewer" LIBRARY'))
say 'loaded'
exit
refused:
  say condition('o')~code
  say 'loader ran' .local~hasIndex('SPECNEWER.LOADED')
```

```output
98.982
loader ran 0
```

```rexx
call load
say .context~package~loadLibrary('specnewer')
say rxfuncadd('FxNewer', 'specnewer')
call bind
say 'loader ran' .local~hasIndex('SPECNEWER.LOADED')
exit
load:
  signal on syntax name refused
  say .context~package~loadLibrary('specnewer')
  return
bind:
  signal on syntax name refused
  p = .package~new('n1zqrefused', .array~of('::routine r external "LIBRARY specnewer FxNewer"'))
  say 'bound'
  return
refused:
  say condition('o')~code
  return
```

```output
98.982
1
1
90.999
loader ran 0
```

```rexx
signal on syntax name a
say rxfuncadd('FxNewer', 'specnewer') rxfuncquery('FxNewer')
a: say condition('o')~code
call rxfuncdrop 'FxNewer'
```

```output
98.982
```

r[native.loading.table]
The names in a package's routine table are compared without regard to case.
When two rows have names that differ only in case, a call of that name runs
the later row, and an `EXTERNAL` declaration whose entry is that name binds
the earlier one, as [the entry rule](r:native.loading.entry) finds it. The
fixture's table has `FxTwin` before `FXTWIN`.

```rexx
say fxtwin() 'FxTwin'() twin()
::requires 'specfixture' LIBRARY
::routine twin external "LIBRARY specfixture fxtwin"
```

```output
second row second row first row
```

r[native.loading.entry]
The entry that an `EXTERNAL "LIBRARY library entry"` declaration names is
looked for in the routine table for a [`::ROUTINE`](r:dir.routine.external)
directive and in the method table for a [`::METHOD`](r:dir.method.external)
directive, and is matched without regard to case. A declaration without an
entry names the routine's or the method's own name. The two tables are
separate: a routine is not found as a method, which raises `SYNTAX 90.998`,
and a method is not found as a routine, which raises `90.999`, as an entry
that neither table has does. The routine that a declaration binds can be
called by the name that the directive gives it, and the method is the method
of that name of the class. The class methods `loadExternalRoutine` of
[`Routine`](../classes/routine.md) and `loadExternalMethod` of
[`Method`](../classes/method.md) take the same operand.

```rexx
o = .n1zqk~new
say hi() fxecho('own name') (o~me == o) o~fxmessage
say .routine~loadExternalRoutine('zz', 'LIBRARY specfixture FxAdd')~call(1, 2)
say .method~loadExternalMethod('m', 'LIBRARY specfixture FXSELF')~class
call try '::routine r external "LIBRARY specfixture FxSelf"'
call try '::routine r external "LIBRARY specfixture FxNoSuch"'
call try '::class k', '::method m external "LIBRARY specfixture FxHello"'
call try '::class k', '::method fxecho external "LIBRARY specfixture"'
exit
try:
  signal on syntax name e
  src = .array~new
  do i = 1 to arg()
    src~append(arg(i))
  end
  p = .package~new('n1zqentry', src)
  say src~makestring('l', ' / ') '=> ok'
  return
e: say src~makestring('l', ' / ') '=>' condition('o')~code
  return
::routine hi external "LIBRARY specfixture FXHELLO"
::routine fxecho external "LIBRARY specfixture"
::class n1zqk
::method me external "LIBRARY specfixture fxself"
::method fxmessage external "LIBRARY specfixture"
```

```output
hello from specfixture own name 1 FXMESSAGE
3
The Method class
::routine r external "LIBRARY specfixture FxSelf" => 90.999
::routine r external "LIBRARY specfixture FxNoSuch" => 90.999
::class k / ::method m external "LIBRARY specfixture FxHello" => 90.998
::class k / ::method fxecho external "LIBRARY specfixture" => 90.998
```

r[native.loading.classic-row]
A row of a package's routine table may be a classic function, which is called
as [the classic call rule](r:native.loading.classic-call) says for a classic
function that RXFUNCADD registered.

```rexx
say fxclassicjoin('a', , 'c')
::requires 'specfixture' LIBRARY
```

```output
FXCLASSICJOIN:3:a,(),c
```

## The lifetime of a library

> **Note.** A process can hold more than one interpreter instance at a time: the
> command-line interpreter creates one for the program it runs, and a host
> creates as many as it likes through the interpreter's C interface. The
> reference for that interface fixes when a library's loader and unloader run in
> terms of these instances, in its description of the `packageLoader` and
> `packageUnloader` fields of `RexxPackageEntry`. The rules below say what that
> means for a library with a package entry. Their examples need two instances in
> one process, which a single Rexx program cannot create, so each is told in
> words, and the tests that cite the rule run it with a test library of their
> own, not one of [the fixture libraries](index.md#the-fixture-libraries), whose
> loader prints the line `loader` and whose unloader prints `unloader`.

r[native.loading.shared]
A library is loaded for the process, not for one instance. Its package entry's
loader runs once, when the first instance of the process loads the library. An
instance that loads the library while another instance that loaded it is still
live runs no loader: the two use one copy of the library, its static storage
included. Such a load, and a load that another thread makes through the
instance running the loader, completes only once the loader has returned, except
where [the re-entrancy rule](r:native.loading.reentrant) lets it go on. Only a
load waits: what a call by name of one of the library's routines does while the
loader is still running on another thread is unspecified for the program, and
the routine may find the library not yet set up, but the interpreter does not
crash, corrupt its own state or deadlock for it. A load waits for the loader of
that library only: a load of another library, which no thread is loading, does
not wait for it. While a load waits, other threads may
call into the instance it is made through, the thread running the loader
included. Whether two live instances share one load when the same name finds a
different file for each is unspecified.

> **Note.** For example, a host creates two instances, and each loads the test
> library before the host terminates either. The test library prints `loader`
> once, while the first instance loads it.

r[native.loading.unload]
A library's unloader runs once, when the last live instance of the process is
terminated, after that instance's last-chance `UNINIT` methods. Terminating an
instance while another is still live runs no unloader, whichever of them loaded
the library. The instance that is terminated last runs the unloader of each
library the process holds, once. That is every library loaded since the previous
such termination, apart from those whose unloaders an earlier termination ran
while an instance it left live still held them, as [the re-entrancy
rule](r:native.loading.reentrant) says. A library that one of these unloaders
loads, and that the process had not loaded before, is among them: its loader
runs inside that unloader, and its unloader runs later in the same termination.
A library still loading on another thread when that termination comes to it is
left to the instance that still holds it, and its unloader runs when that
instance is the last to be terminated. Where a program that the command-line
interpreter runs is the only instance of its process, as it is unless an
extension creates another, the unloaders of its libraries run when it ends.
An unloader runs as part of that last instance's termination, so what it writes
goes to that instance's output and error streams. A host that runs several
programs in one process through the `correxxt` Rust crate runs each as an
instance of the process, and they share one round of loads. The process holds
one copy of a library and of its static storage, as [the shared-load
rule](r:native.loading.shared) says, so a library is loaded once for all of
them, and its unloader runs at the end of whichever of them ends last. No rule
fixes the order in which one termination runs the unloaders of several libraries.

> **Note.** For example, the host of the [shared-load
> example](r:native.loading.shared) terminates the first instance and then the
> second. The test library prints `unloader` once, while the second instance
> is terminated.

r[native.loading.unload.deviation.273]
When one termination runs the unloaders of more than 16 libraries, their order
can differ from the one that ooRexx has. With up to 16 it is the same. A library
should not rely on either.

r[native.loading.again]
The last live instance of a process stays live until the unloaders its
termination runs have returned. Once they have, every library whose unloader
ran is closed. That holds also where an unloader created an instance and left
it live, as [the re-entrancy rule](r:native.loading.reentrant) lets it: the
libraries that instance shared with the last instance are closed with the
others, and its own termination does not run their unloaders again. When an
instance created after that loads a library whose unloader ran, the library's
loader runs again, and its unloader runs again when the last instance live with
it is terminated. An instance that another thread creates while the last one's
unloaders are still running is created only once they have returned, so a
loader of the later instance never runs inside an unloader of the earlier ones,
except where the re-entrancy rule lets it go on.

> **Note.** For example, after the two instances of the [unload
> example](r:native.loading.unload) have been terminated, the host creates a
> third instance, which loads the test library, and terminates it. The host
> sees `loader`, `unloader`, `loader`, `unloader` in that order, and no other
> line of the library's.

r[native.loading.reentrant]
A thread that is running a loader or an unloader never waits for its own hook.
What the [shared](r:native.loading.shared) and [again](r:native.loading.again)
rules make other threads wait for, it goes on without. A thread's lineage is
that thread, and for the thread an instance runs on, the lineage of the thread
that created the instance too, so the lineage passes through every instance
created in turn. An [attached](r:native.threads.attach) thread does not take on
the lineage of the thread that created its instance. While a loader or an
unloader runs, the instance running it is in a call into a native library, in
the sense of [Deviation 178](r:native.threads.attach.deviation.178): a message
that an attached thread sends to that instance meanwhile runs without waiting
for the hook to return. A hook may therefore wait for a thread that calls into
the instance running it, for instance through a load that waits for the loader
another thread runs. A loader that loads, with the thread context it is handed,
the library whose loader it is finds the library loaded: the load completes at
once and runs no loader. A loader or an unloader that loads another library, or
creates an instance that loads a library, gets that load and that creation
without waiting. Where the load is the first of the library in the process, the
library's own loader runs inside the hook that asked for it. Where the library
is already loading on a thread of the loading thread's lineage, the load finds
it and runs no second loader. An instance a hook creates is created without
waiting, and is a live instance like any other. An instance that an unloader of
the last instance creates shares the libraries that instance holds, as the last
instance is still live: a library it loads that the process holds runs no
loader, and its termination, while that instance is live, is not the last and
runs no unloader. Where it is still live once that instance's termination has
ended, it is the last live instance, but its own termination runs none of the
unloaders that termination ran a second time, and an instance created after it
loads those libraries afresh. A load does not wait for a loader where the thread
running that loader waits, directly or through other such waits, for a thread of
the loading thread's lineage: the load finds the library loaded and runs no
loader. Two loaders that each load the other's library therefore do not wait for
each other. In the same way, an instance created while the last instance's
unloaders run is not made to wait for them where the thread running them waits
so: it shares the libraries, as an instance an unloader creates does. Only the
waits these rules make count here. A loader must not wait in any other way for a
thread outside its lineage that loads the loader's own library before the loader
returns, and an unloader of the last instance must not wait so for a thread that
creates an instance: the rules above make such a thread wait for the hook, and
the two would wait for each other.

> **Note.** For example, a loader of the test library creates an instance that
> loads the test library, and terminates it. The host sees `loader` and then
> the lines of the instance's creation and termination, and the library's
> loader does not run a second time.

r[native.loading.static]
Whether a library's static storage starts afresh when [a later
instance](r:native.loading.again) loads it again is unspecified. The process
may keep the library's code and data in memory from one load to the next, for
example while code of the library may still be running on a thread of its own.
A library that needs its static storage in a known state sets it in its loader
and releases what it holds in its unloader. Once a library has been loaded in
the process, a later load by the same name may find that copy again, even where
the name would no longer lead to it, for instance after the search path has
changed: whether a later load looks the name up afresh is unspecified. The
reference gives a library without a package entry, whose functions RXFUNCADD or
the C interface register, no loader and no unloader, and says nothing of when it
is unloaded: whether it stays loaded after the instance that registered its
functions ends is unspecified too.

> **Note.** For example, a library that counted its loads in a static variable
> could print `2` or `1` at the third instance's load in the [later-instance
> example](r:native.loading.again). The test library therefore prints its lines
> without counting.

## Classic functions

r[native.loading.classic]
For a library without a package entry, `RXFUNCADD(name, module, procedure)`
registers `name` for the function that the library exports under the name
`procedure`, looked up as it is spelled and, when that finds nothing, in
capitals. An omitted `procedure` is `name`. When the library exports such a
function, the call answers `0` and `name` can be called from then on. When it
does not, the call answers `1` and registers nothing, as for [an unknown
library](r:bif.rxfuncadd.unknown-library): RXFUNCQUERY answers `1` and a call
raises `SYNTAX 43.1`. A registration of
a classic function is the kind that RXFUNCDROP removes, after which a call
raises `43.1`.

```rexx
say rxfuncadd('MyJoin', 'specclassic', 'FxClassicJoin')
say myjoin('x')
say rxfuncadd('MyUpper', 'specclassic', 'FxClassicUpper') myupper('y')
say rxfuncadd('MyLower', 'specclassic', 'fxclassicjoin') rxfuncquery('MyLower')
signal on syntax name a
say mylower('z')
a: say condition('o')~code
say rxfuncdrop('MyJoin') rxfuncdrop('MyUpper') rxfuncdrop('MyLower')
signal on syntax name b
say myjoin('x')
b: say condition('o')~code
```

```output
0
MYJOIN:1:x
0 MYUPPER:1:y
1 1
43.1
0 0 1
43.1
```

```rexx
say rxfuncadd('FxClassicJoin', 'specclassic')
say fxclassicjoin('x')
say rxfuncdrop('FxClassicJoin')
```

```output
0
FXCLASSICJOIN:1:x
0
```

r[native.loading.classic-call]
A classic function receives its arguments as strings, in order, and an omitted
argument as no string; the number of arguments does not count omitted ones at
the end. It receives the name of the function in capitals, however the call
spelled it. Its answer is the result of the call. A function that leaves no
result makes a function call raise `SYNTAX 44.1` and a CALL drop the variable
`RESULT`, and a function that refuses the call raises `SYNTAX 40.1`, whose
`ADDITIONAL` array has one item, the name of the function as it was registered,
in capitals, which says which function refused.

```rexx
call rxfuncadd 'MyJoin', 'specclassic', 'FxClassicJoin'
call rxfuncadd 'MyNone', 'specclassic', 'FxClassicNone'
call rxfuncadd 'MyFail', 'specclassic', 'FxClassicFail'
say myjoin(1, , 3) myjoin(1, , ) myjoin(, 2)
call myjoin 'a', 'b'
say result
signal on syntax name a
say mynone()
a: say condition('o')~code
signal off syntax
result = 'set'
call mynone
say symbol('RESULT')
signal on syntax name b
say myfail()
b: say condition('o')~code condition('o')~additional[1]
call rxfuncdrop 'MyJoin'
call rxfuncdrop 'MyNone'
call rxfuncdrop 'MyFail'
```

```output
MYJOIN:3:1,(),3 MYJOIN:1:1 MYJOIN:2:(),2
MYJOIN:2:a,b
44.1
LIT
40.1 MYFAIL
```

```rexx
call rxfuncadd 'MyJoin', 'specclassic', 'FxClassicJoin'
say 'MyJoin'('a') 'myjoin'()
call rxfuncdrop 'MyJoin'
```

```output
MYJOIN:1:a MYJOIN:0:
```

r[native.loading.classic-package]
A function that a host registers through the interpreter's C interface with
`RexxRegisterFunctionDll`, for a procedure of a library that has a package
entry, is looked up when it is called as [for a library without
one](r:native.loading.classic): the function that the library exports under the
name of the procedure, as it is spelled and, when that finds nothing, in
capitals. When the function found is the entry point of a typed row of the
package's routine table, whatever the row's name, the registration resolves to
nothing, and a typed routine found as spelled is not passed over for a function
in capitals: a call raises `SYNTAX 43.1`, while RXFUNCQUERY answers `0`, since
the registration is there. A name that only a row of the table carries, with no
function exported under it, resolves to nothing as well. Any other function
found, a classic row's or one that the table does not list, is called as [a
classic function](r:native.loading.classic-call). Whether a registration that
names the function of a row of the package's method table resolves is
unspecified. A Rexx program cannot make such a registration, so the rule is told
in words, and the tests that cite it use a test library of their own.

r[native.loading.registered]
A [`::ROUTINE`](r:dir.routine.external) directive with `EXTERNAL "REGISTERED
library entry"` declares a classic function: when the package is installed,
the routine's name is registered for the function `entry` of the library, as
RXFUNCADD of the routine's name, the library and the entry registers it, and
the routine is that function. An omitted entry is the routine's name, which is
in capitals. The routine stays bound after RXFUNCDROP removes the
registration. When the library exports no such function, the directive raises
`SYNTAX 90.999` and leaves no registration behind.

```rexx
say rxfuncquery('n1zqrr')
say n1zqrr(1, 2)
say rxfuncdrop('n1zqrr') rxfuncquery('n1zqrr')
say n1zqrr(3)
::routine n1zqrr external "REGISTERED specclassic FxClassicJoin"
```

```output
0
N1ZQRR:2:1,2
0 1
N1ZQRR:1:3
```

```rexx
r = .context~package~findRoutine('n1zqrc')
say r~call(1, 2) r~callWith(.array~of('a'))
call rxfuncdrop 'n1zqrc'
say r~call(3)
::routine n1zqrc external "REGISTERED specclassic FxClassicJoin"
```

```output
N1ZQRC:2:1,2 N1ZQRC:1:a
N1ZQRC:1:3
```

```rexx
signal on syntax name e
p = .package~new('n1zqreg', -
  .array~of('::routine n1zqqq external "REGISTERED specclassic FxNoSuch"'))
say 'installed'
e: say condition('o')~code
say rxfuncquery('n1zqqq') rxfuncdrop('n1zqqq') rxfuncquery('n1zqqq')
```

```output
90.999
1 1 1
```
