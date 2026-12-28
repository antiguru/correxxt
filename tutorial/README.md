# Tutorial and playground

An interactive tutorial for Rexx, and a playground for any program. Both run in the reader's browser
on correxxt itself. The site publishes them as
[`tutorial/`](https://antiguru.github.io/correxxt/tutorial/) and
[`playground/`](https://antiguru.github.io/correxxt/playground/). [The
design](../docs/design/tutorial.md) says how they work and what they leave out.

## Run it

```sh
rustup target add wasm32-wasip1 wasm32-unknown-unknown
tutorial/build.sh
python3 -m http.server -d tutorial/page
```

Then open <http://localhost:8000/> or <http://localhost:8000/playground.html>. After a change to a lesson, the script or the style, reload the
page. Only a change to the interpreter or the highlighter needs `build.sh` again. The links to the
specification work on the published site only.

## Test it

```sh
node tutorial/test.mjs              # every lesson, or those that you name
CHROME=chromium node tutorial/test-page.mjs
```

The first runs the lessons in Node. The second uses both pages in Chrome, and writes screenshots to
the directory that you name after it.

## Write a lesson

A lesson is `page/lessons/NAME.md`, and `page/lessons/lessons.txt` gives the order and the parts.
The file has the title, the text, and then these headings and blocks:

| Part | Holds |
|---|---|
| `program` block | the program that the editor starts with |
| `output` block | what that program writes |
| `typed` block | the input that the test gives it, where it reads any |
| `## Task`, `## Hint` | text, where the lesson has a task |
| `answer` block | a program that solves the task |
| `input` block, any number | the input of a check. The reader's program and the answer run on each |
| `settings` block | `spec:`, the page of the specification to read on in |

The text has paragraphs, lists, `code` and *emphasis*, and a `rexx` block shows a piece of a program.
Give a task two inputs where one would let a fixed text pass. Write the text and the programs
yourself, and copy neither from ooRexx's documentation nor from another tutorial.
