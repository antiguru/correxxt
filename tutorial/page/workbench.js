// The editor, the console and the buttons that run a program. The tutorial and the playground both
// put one into their page.

import { errorLine, missingInBrowser } from "./engine.js";
import { highlight, load as loadHighlighter } from "./highlight.js";
import { Runner } from "./runner.js";

/** How many lines the console keeps. */
const MOST_LINES = 5000;

const ENDINGS = {
  stopped: "Stopped.",
  "too much output": "Stopped, because the program had written 2 MB.",
};

const PARTS = `
  <div class="bar">
    <button id="run" class="main" title="Ctrl+Enter in the editor">Run</button>
    <span id="state" role="status">Loading the interpreter</span>
    <span id="aside"></span>
  </div>
  <div class="panes">
    <div id="editor">
      <div id="gutter" aria-hidden="true"></div>
      <div class="code">
        <pre id="shown" aria-hidden="true"></pre>
        <textarea id="program" aria-label="Program" spellcheck="false" autocapitalize="off"
          autocomplete="off" autocorrect="off" wrap="off"></textarea>
      </div>
    </div>
    <div class="answers">
      <label id="given-label" hidden>
        Input for the whole run, since this browser cannot pause a program to ask for it
        <textarea id="given" rows="3" spellcheck="false"></textarea>
      </label>
      <div id="result" role="status" hidden></div>
      <div id="console">
        <pre id="output" role="log" aria-label="Output"></pre>
        <form id="asking" hidden>
          <input id="answer" aria-label="Input for the program" autocomplete="off"
            autocapitalize="off" spellcheck="false">
          <button>Enter</button>
          <button id="end-input" type="button">End input</button>
        </form>
      </div>
    </div>
  </div>`;

export const byId = (id) => document.getElementById(id);

/** An element of kind `tag`, with `className` and what it holds. */
export function make(tag, className, ...children) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  element.append(...children);
  return element;
}

/** `program` as coloured pieces of a page. */
export function coloured(program) {
  return highlight(program).map(({ text, name }) => (name ? make("span", name, text) : text));
}

export class Workbench {
  /** Fills `section`. `edited(program)` is called for each change that the reader makes. */
  constructor(section, edited) {
    section.innerHTML = PARTS;
    this.edited = edited;
    this.runner = new Runner();
    this.editor = byId("program");
    this.original = "";
    this.running = null;
    this.wrongLine = null;
    this.rows = { code: [], gutter: [] };
    this.marks = new Map();
    /** What waits to be drawn. Drawing each write would keep the page from doing anything else while
     * a program writes without end. */
    this.undrawn = [];
    this.drawing = null;
    this.endsLine = true;
    this.tabLeaves = false;
    /** The buttons that wait until a run is over. */
    this.waiting = [];
    /** Called when a run is over. */
    this.runEnded = () => {};

    byId("given-label").hidden = Runner.canAsk();
    byId("run").addEventListener("click", () => (this.running ? this.running.stop() : this.run()));
    byId("asking").addEventListener("submit", (event) => {
      event.preventDefault();
      this.answer(byId("answer").value);
    });
    byId("end-input").addEventListener("click", () => this.answer(null));
    this.editor.addEventListener("keydown", (event) => this.typed(event));
    this.editor.addEventListener("input", () => {
      this.wrongLine = null;
      this.edited(this.program);
      this.showProgram();
    });
    this.reset = this.addButton("reset", "Start over", () => {
      this.open(this.original, this.original);
      this.edited(this.original);
    }, { aside: true });
  }

  /** Loads the highlighter, which the first program needs. */
  load() {
    return loadHighlighter();
  }

  /** Loads the interpreter, and says so until it is there. */
  async loadInterpreter() {
    await this.runner.load();
    if (!this.running) byId("state").textContent = "";
  }

  /** Adds a button beside *Run*, which waits while a program runs, or with `aside` a quiet one in
   * front of the others at the bar's end. */
  addButton(id, label, pressed, { aside = false } = {}) {
    const button = make("button", aside ? "quiet" : "", label);
    button.id = id;
    button.addEventListener("click", pressed);
    if (aside) byId("aside").prepend(button);
    else {
      byId("run").after(button);
      this.waiting.push(button);
    }
    return button;
  }

  get program() {
    return this.editor.value;
  }

  /** Puts `program` into the editor. *Start over* brings `original` back. */
  open(program, original) {
    this.running?.stop();
    this.original = original;
    this.editor.value = program;
    this.wrongLine = null;
    this.showProgram();
    this.clear();
  }

  // The editor: a transparent text area over the coloured program.

  showProgram() {
    const text = this.program;
    const numbers = text.split("\n").map((_, index) => make("span", "", String(index + 1)));
    byId("gutter").replaceChildren(...numbers.flatMap((number) => [number, "\n"]));
    // One element for each line, so that one can be marked.
    const rows = [make("span", "")];
    for (const { text: piece, name } of highlight(text)) {
      piece.split("\n").forEach((segment, index) => {
        if (index > 0) {
          rows.at(-1).append("\n");
          rows.push(make("span", ""));
        }
        if (segment) rows.at(-1).append(name ? make("span", name, segment) : segment);
      });
    }
    this.rows = { code: rows, gutter: numbers };
    for (const [name, lines] of this.marks) this.mark(name, lines);
    this.mark("wrong", this.wrongLine === null ? [] : [this.wrongLine]);
    // The last line has a height only with something in it.
    byId("shown").replaceChildren(...rows, "\n");
    this.reset.disabled = text === this.original;
  }

  /** Gives the lines of these numbers, and no others, the class `name` until another call. */
  mark(name, lines) {
    this.marks.set(name, lines);
    const wanted = new Set(lines);
    for (const rows of Object.values(this.rows)) {
      rows.forEach((row, index) => row.classList.toggle(name, wanted.has(index + 1)));
    }
  }

  /** The number of the line the cursor is on. */
  get line() {
    return this.program.slice(0, this.editor.selectionStart).split("\n").length;
  }

  insert(text) {
    // `execCommand` keeps the editor's undo, which setting its value would lose.
    if (!document.execCommand("insertText", false, text)) {
      const { selectionStart, selectionEnd } = this.editor;
      this.editor.setRangeText(text, selectionStart, selectionEnd, "end");
      this.editor.dispatchEvent(new Event("input"));
    }
  }

  typed(event) {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      if (!this.running) this.run();
    } else if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      const before = this.program.slice(0, this.editor.selectionStart);
      this.insert(`\n${/[^\n]*$/.exec(before)[0].match(/^ */)[0]}`);
    } else if (event.key === "Tab" && !event.shiftKey && !this.tabLeaves) {
      event.preventDefault();
      this.insert("  ");
    }
    // Escape and then Tab leaves the editor from the keyboard.
    this.tabLeaves = event.key === "Escape";
  }

  /** Marks the line that an error report in `errors` names, or none. */
  markError(errors) {
    const line = errorLine(errors);
    if (line === this.wrongLine) return;
    this.wrongLine = line;
    this.showProgram();
  }

  // The console.

  /** Empties the console and takes a result away. */
  clear() {
    clearTimeout(this.drawing);
    this.drawing = null;
    this.undrawn = [];
    this.endsLine = true;
    byId("output").replaceChildren();
    byId("asking").hidden = true;
    byId("result").hidden = true;
  }

  print(text, className) {
    if (!text) return;
    this.endsLine = text.endsWith("\n");
    const last = this.undrawn.at(-1);
    if (last?.className === className) last.text += text;
    else this.undrawn.push({ text, className });
    this.drawing ??= setTimeout(() => this.draw(), 16);
  }

  draw() {
    clearTimeout(this.drawing);
    this.drawing = null;
    const pane = byId("console");
    const output = byId("output");
    const atEnd = pane.scrollHeight - pane.scrollTop - pane.clientHeight < 40;
    output.append(...this.undrawn.map(({ text, className }) => make("span", className, text)));
    this.undrawn = [];
    let kept = 0;
    for (const piece of [...output.children].reverse()) {
      const lines = piece.textContent.split("\n");
      if (kept >= MOST_LINES) piece.remove();
      else if (kept + lines.length > MOST_LINES) {
        piece.textContent = lines.slice(kept - MOST_LINES).join("\n");
      }
      kept += lines.length;
    }
    if (atEnd) pane.scrollTop = pane.scrollHeight;
  }

  /** Puts a line of the page's own under what the program wrote. */
  note(text) {
    this.print(`${this.endsLine ? "" : "\n"}${text}\n`, "note");
  }

  // Running.

  setRunning(run, state) {
    this.running = run;
    byId("run").textContent = run ? "Stop" : "Run";
    for (const button of this.waiting) {
      button.disabled = run !== null;
    }
    byId("state").textContent = state;
  }

  /** Runs the program. `stopped` steps it, as `Runner.start` says. */
  async run({ stopped } = {}) {
    this.clear();
    this.markError("");
    let errors = "";
    let wrote = false;
    const current = this.runner.start(this.program, {
      write: (number, text) => {
        wrote = true;
        if (number === 2) errors += text;
        this.print(text, number === 2 ? "error" : "");
      },
      ask: () => {
        this.draw();
        byId("asking").hidden = false;
        byId("state").textContent = "Waiting for input";
        byId("answer").focus();
      },
      input: Runner.canAsk() ? undefined : byId("given").value,
      stopped,
    });
    this.setRunning(current, "Running");
    let ended;
    try {
      ended = await current.ended;
    } catch (error) {
      this.note(`The interpreter failed: ${error.message}`);
    }
    if (this.running !== current) return;
    this.setRunning(null, "");
    this.runEnded();
    byId("asking").hidden = true;
    if (ENDINGS[ended]) this.note(ENDINGS[ended]);
    else if (ended === "end" && !wrote) this.note("The program ended and wrote nothing.");
    const missing = missingInBrowser(errors);
    if (missing) this.note(missing);
    this.draw();
    this.markError(errors);
  }

  answer(text) {
    if (!this.running) return;
    if (text !== null) this.print(`${text}\n`, "typed");
    this.draw();
    byId("answer").value = "";
    byId("asking").hidden = true;
    byId("state").textContent = "Running";
    this.running.answer(text === null ? null : `${text}\n`);
  }

  /** Shows a box over the console: `message` as nodes, and pairs of a name and a value. */
  showResult(good, message, details = []) {
    const box = byId("result");
    box.className = good ? "good" : "bad";
    const list = details.flatMap(([name, value]) => [make("dt", "", name), make("dd", "", value)]);
    box.replaceChildren(make("p", "", ...message));
    if (list.length > 0) box.append(make("dl", "", ...list));
    box.hidden = false;
  }
}

/** Why a run that did not come to its end stopped. */
export function endingOf(ended) {
  return ENDINGS[ended] ?? "Your program ended with an error.";
}
