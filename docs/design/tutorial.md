# Tutorial and playground

Two pages run Rexx programs in the browser, on correxxt itself. The *tutorial* teaches Rexx to
someone who has programmed before. The *playground* runs any program, and a link can bring one. A
reader needs no installation and no account, and nothing they type leaves the browser.

The tutorial is built like the [one of differential
dataflow](https://github.com/TimelyDataflow/differential-dataflow/pull/1198): lessons are Markdown
files, and the interpreter is a WebAssembly module. The site has the two pages as `tutorial/` and
`playground/`, beside the specification.

## What a reader sees

Both pages have the same workbench, an editor with a console and the buttons of a run
(`tutorial/page/workbench.js`):

* **Run** (Ctrl+Enter) starts the program, and its output appears as the program writes it. The
  button is **Stop** while the program runs, so a program that never ends does no harm.
* **Input** is typed into the console, where a field appears when the program asks with `PULL`. An
  *End input* button stands for the end of the input.
* **An error** keeps the interpreter's own report. The editor marks the line that the report names.
* **Start over** brings back the program that the page opened with.

### The tutorial

A lesson has its text on the left and the workbench on the right. On a narrow screen they stand one
below the other. A list of the lessons opens from the header and marks those that are done.

* **Check** is there where the lesson has a task. It says that the task is done, or shows the first
  line that differs, with the input that led to it.
* **Hint** and **Show an answer** stay closed until the reader opens them.
* **Open in the playground** takes the program along.

The page keeps the reader's programs and finished lessons in the browser's local storage.

### The playground

The playground has the workbench alone. Its address holds the program: `#program=`, and then the
program in percent encoding, as in [this greeting](https://antiguru.github.io/correxxt/playground/#program=name%20%3D%20%27Ada%27%0Asay%20%27Hello%2C%27%20name). The address follows what
the reader types, so a reload or a bookmark brings the program back, and **Copy link** copies it.

A program that a link brings waits for *Run*, under a line that says where it came from. A link
therefore starts nothing by itself. The part of an address after `#` is not sent to the server, so
only those who have the link see the program.

#### The IR

**IR** opens a pane with the ops that each clause compiles to, listed again as the program changes.
Pointing at an op, or the arrow keys, mark three things:

* the ops of its clause, and the clause in the editor;
* the clauses that make one construct with it, a `SELECT` with its branches for example;
* its branches, as arrows to the ops it can go to and from those that come to it.

The cursor in the editor marks the clause it is on. A press on a line's or an op's number sets a
breakpoint. **Step op**, **Step clause**, **Step over** and **Continue** start the program, or run it
on from where it is stopped. At a stop the pane shows the registers and the variables, with those that
the last step changed in another colour. The [architecture](architecture.md#the-ir-view) has what the
page and the interpreter say to each other. An older browser cannot suspend the module, so it has the
listing and no stepping.

## Lessons

Each lesson has one idea, a program that shows it, and mostly a task that changes the program. The
last column names the page of the specification that a lesson links to.

| Part | Lesson | Idea | Specification |
|---|---|---|---|
| First programs | Say something | `SAY`, clauses, comments | `instructions/say.md` |
| | Names and values | assignment, joining strings | `expressions/concatenation.md` |
| | Numbers | arithmetic, `//` and `%`, `NUMERIC DIGITS` | `expressions/arithmetic.md` |
| | Ask a question | `PARSE PULL`, `PULL` | `instructions/pull.md` |
| | When it goes wrong | reading an error report | `conditions/errors.md` |
| Choices and loops | Choose | `IF`, `THEN DO`, comparison | `instructions/if.md` |
| | Choose among many | `SELECT` | `instructions/select.md` |
| | Count | `DO` with a control variable | `instructions/do.md` |
| | Repeat until done | `DO WHILE`, `UNTIL`, `LEAVE`, `ITERATE` | `instructions/loop.md` |
| Text | Cut and search | `SUBSTR`, `POS`, `LEFT`, `CHANGESTR` | `builtins/index.md` |
| | Words | `WORD`, `WORDS`, `SUBWORD` | `builtins/index.md` |
| | Take a line apart | `PARSE VAR` into words | `instructions/parse.md` |
| | Parse by pattern | literal and position patterns | `parsing/patterns.md` |
| Your own parts | Functions | labels, `ARG`, `RETURN`, `PROCEDURE` | `instructions/procedure.md` |
| | Routines | `::ROUTINE`, `USE ARG` | `directives/routine.md` |
| | Stems | compound variables | `expressions/variables.md` |
| | Count things | a stem as a table | `expressions/variables.md` |
| Objects | Send a message | `~`, methods of strings | `expressions/messages.md` |
| | Arrays | `.array~of`, `DO OVER` | `classes/array.md` |
| | Tables | `.stringTable`, `[]` | `classes/stringtable.md` |
| | Your own class | `::CLASS`, `::METHOD`, `EXPOSE` | `directives/class.md` |
| | Build on a class | `SUBCLASS`, `self~method:super` | `directives/class.md` |
| Running programs | Handle an error | `SIGNAL ON SYNTAX`, `CONDITION` | `conditions/traps.md` |
| | Files | `LINEOUT`, `LINEIN`, `LINES` | `builtins/linein.md` |
| | Watch it run | `TRACE` | `instructions/trace.md` |
| | Two things at once | `START`, `RESULT` | `concurrency/index.md` |
| | Where next | what the page left out | `introduction.md` |

## Checking a task

The page runs the reader's program and the lesson's answer on the same input and compares what the
two write. A lesson gives more than one input where a fixed text could pass otherwise, and each
input gets a run of its own. The comparison ignores blanks at the end of a line and empty lines at
the end of the output. A run that takes more than ten seconds fails the check.

## The interpreter in the pages

`src/browser` is the `rexx` command [built for WebAssembly](architecture.md#webassembly), and
`tutorial/page/wasi.js` answers its system calls over files in memory. The module is 4.9 MB, of which
a browser downloads 1.8 MB compressed. It holds the class library, so the first program starts once
it is there.

Each run starts in a web worker of its own, which leaves nothing behind for the next. *Stop* ends
the worker. A program that waits for input suspends the module through [JavaScript Promise
Integration](https://web-platform-dx.github.io/web-features-explorer/features/wasm-jspi), which
Chrome, Edge, Firefox and Safari have had since September 2026. On an older browser the page asks
for the whole input before the run.

Three limits keep a program from harming the page. A run ends once it has written 2 MB,
`REXX_HEAP_LIMIT` bounds the objects of a program at 256 MiB, and recursion raises error 11 before
it reaches the browser's own stack limit. The page draws output in batches, so a program that writes
without end leaves *Stop* usable.

## What a browser cannot do

A browser has no processes, sockets or shared libraries, so commands, `rxsock`, `rxunixsys` and
native extensions are missing, and so are the RexxUtil functions that call Unix directly, such as
`SysFileTree`. A command answers the return code of one that is not found, a library that a
directive names raises error 98, and a missing routine raises error 43. The console adds a line that
names the reason. Files work, the methods of `.File` included, and last until the run ends. The last
lesson says what an installed correxxt adds.

## Building, testing and publishing

`tutorial/build.sh` builds the module and the highlighter of the specification's examples into
`tutorial/page/`, which is then the whole site. It writes the notices of the module's third-party
code beside them, as a release's archive has them. `node tutorial/test.mjs` runs every lesson as the
page does: each program must do what its lesson says, each answer must pass its own check, and the
program that the lesson starts with must not. It also fails for a link to a page that the
specification lacks. A second test drives the page in Chrome, where it types input, stops an endless
loop, checks a task, follows a link to the playground and steps through a program's IR. Both run in the `wasm` job of `test.yml`.

`deploy-spec.yml` publishes the page beside the other documents: `tutorial/main/` from `main`,
`tutorial/<tag>/` for each tag, and `tutorial/` leading to the newest tag. Each of these directories
has both pages, which share the module and the scripts, and `playground/` leads to the newest tag's
playground with the program of the link. The site's first page links to both. The branch that holds the site keeps every module it has had, so a push to `main`
publishes a new one only where `tutorial/` or `src/browser` has changed. A change to the interpreter
alone reaches the page with the next of those, or when the workflow is started by hand.
