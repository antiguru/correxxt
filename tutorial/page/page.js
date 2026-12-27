// The page: shows a lesson, keeps what the reader types, runs it and checks it.

import { check, errorLine, missingInBrowser } from "./engine.js";
import { highlight, load as loadHighlighter } from "./highlight.js";
import { inline, readLesson, readList } from "./lessons.js";
import { Runner } from "./runner.js";

const byId = (id) => document.getElementById(id);
const runner = new Runner();
const editor = byId("program");
const output = byId("output");

/** How many lines the console keeps. */
const MOST_LINES = 5000;

let parts = [];
let lesson = null;
let running = null;
let wrongLine = null;

/** An element of kind `tag`, with `className` and what it holds. */
function make(tag, className, ...children) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  element.append(...children);
  return element;
}

// What the reader has typed and finished stays in this browser.

const saved = {
  read(name) {
    try {
      return JSON.parse(localStorage.getItem(`correxxt-tutorial:${name}`)) ?? {};
    } catch {
      return {};
    }
  },
  change(name, changes) {
    try {
      const kept = JSON.stringify({ ...this.read(name), ...changes });
      localStorage.setItem(`correxxt-tutorial:${name}`, kept);
    } catch {
      // A browser may refuse storage. The page then forgets when it is closed.
    }
  },
};

// The lesson.

function prose(blocks) {
  const line = (text) => inline(text).map((piece) =>
    piece.kind === "plain" ? piece.text
      : make(piece.kind === "code" ? "code" : "em", "", piece.text));
  return blocks.map((block) => {
    if (block.kind === "code") return make("pre", "", ...coloured(block.text.trimEnd()));
    if (block.kind === "list") {
      return make("ul", "", ...block.items.map((item) => make("li", "", ...line(item))));
    }
    return make("p", "", ...line(block.text));
  });
}

function coloured(program) {
  return highlight(program).map(({ text, name }) => (name ? make("span", name, text) : text));
}

function closed(title, ...content) {
  return make("details", "", make("summary", "", title), ...content);
}

function showLesson(part) {
  const article = byId("lesson");
  article.replaceChildren(
    make("p", "part", part.title), make("h1", "", lesson.title), ...prose(lesson.text));
  if (lesson.answer !== null) {
    article.append(
      make("section", "", make("h2", "", "Task"), ...prose(lesson.task)),
      closed("Hint", ...prose(lesson.hint)),
      closed("Show an answer", make("pre", "", ...coloured(lesson.answer.trimEnd()))));
  }
  if (lesson.spec) {
    const link = make("a", "", "the specification");
    link.href = new URL(`../../spec/${version()}/${lesson.spec}`, location.href);
    article.append(make("p", "further", "Read on in ", link, "."));
  }
}

/** The version that this page is published as, which names its directory. */
function version() {
  return /\/tutorial\/([^/]+)\//.exec(location.pathname)?.[1] ?? "main";
}

const allLessons = () => parts.flatMap(({ lessons }) => lessons);

/** The links under the list of the lessons. */
const ABOUT = [
  ["Specification", "../../spec/VERSION/"],
  ["correxxt on GitHub", "https://github.com/antiguru/correxxt"],
  ["Third-party notices", "THIRD-PARTY-NOTICES.txt"],
];

function showContents() {
  byId("contents").replaceChildren(...parts.map((part) => make("div", "",
    make("h2", "", part.title),
    make("ol", "", ...part.lessons.map((entry) => {
      const link = make("a", saved.read(entry.name).done ? "done" : "", entry.title);
      link.href = `#${entry.name}`;
      if (entry === lesson) link.setAttribute("aria-current", "page");
      return make("li", "", link);
    })))));
  byId("contents").append(make("p", "", ...ABOUT.map(([text, address]) => {
    const link = make("a", "", text);
    link.href = address.replace("VERSION", version());
    return link;
  })));
  const tasks = allLessons().filter(({ answer }) => answer !== null);
  const done = tasks.filter(({ name }) => saved.read(name).done).length;
  byId("progress").textContent = `${done} of ${tasks.length} tasks done`;
}

function openContents(open) {
  byId("contents").hidden = !open;
  byId("contents-button").setAttribute("aria-expanded", String(open));
}

function goTo(link, target) {
  link.hidden = !target;
  if (target) {
    link.href = `#${target.name}`;
    link.title = target.title;
  }
}

function open() {
  const lessons = allLessons();
  const at = Math.max(0, lessons.findIndex(({ name }) => `#${name}` === location.hash));
  running?.stop();
  lesson = lessons[at];
  document.title = `${lesson.title} - correxxt tutorial`;
  goTo(byId("previous"), lessons[at - 1]);
  goTo(byId("next"), lessons[at + 1]);
  showLesson(parts.find((part) => part.lessons.includes(lesson)));
  showContents();
  openContents(false);
  byId("check").hidden = lesson.answer === null;
  editor.value = saved.read(lesson.name).program ?? lesson.program;
  wrongLine = null;
  showProgram();
  clearConsole();
  byId("result").hidden = true;
  window.scrollTo(0, 0);
}

// The editor: a transparent text area over the coloured program.

function showProgram() {
  const text = editor.value;
  const lines = text.split("\n");
  byId("gutter").replaceChildren(...lines.flatMap((_, index) => {
    const number = String(index + 1);
    return [index + 1 === wrongLine ? make("span", "wrong", number) : number, "\n"];
  }));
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
  if (wrongLine !== null) rows[wrongLine - 1]?.classList.add("wrong");
  // The last line has a height only with something in it.
  byId("shown").replaceChildren(...rows, "\n");
  byId("reset").disabled = text === lesson.program;
}

function insert(text) {
  // `execCommand` keeps the editor's undo, which setting its value would lose.
  if (!document.execCommand("insertText", false, text)) {
    editor.setRangeText(text, editor.selectionStart, editor.selectionEnd, "end");
    editor.dispatchEvent(new Event("input"));
  }
}

let tabLeaves = false;

function typed(event) {
  if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    if (!running) run();
  } else if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    const before = editor.value.slice(0, editor.selectionStart);
    insert(`\n${/[^\n]*$/.exec(before)[0].match(/^ */)[0]}`);
  } else if (event.key === "Tab" && !event.shiftKey && !tabLeaves) {
    event.preventDefault();
    insert("  ");
  }
  // Escape and then Tab leaves the editor from the keyboard.
  tabLeaves = event.key === "Escape";
}

// The console.

/** What waits to be drawn. Drawing each write would keep the page from doing anything else while a
 * program writes without end. */
let undrawn = [];
let drawing = null;
let endsLine = true;

function clearConsole() {
  clearTimeout(drawing);
  drawing = null;
  undrawn = [];
  endsLine = true;
  output.replaceChildren();
  byId("asking").hidden = true;
}

function print(text, className) {
  if (!text) return;
  endsLine = text.endsWith("\n");
  const last = undrawn.at(-1);
  if (last?.className === className) last.text += text;
  else undrawn.push({ text, className });
  drawing ??= setTimeout(draw, 16);
}

function draw() {
  clearTimeout(drawing);
  drawing = null;
  const pane = byId("console");
  const atEnd = pane.scrollHeight - pane.scrollTop - pane.clientHeight < 40;
  output.append(...undrawn.map(({ text, className }) => make("span", className, text)));
  undrawn = [];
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
function note(text) {
  print(`${endsLine ? "" : "\n"}${text}\n`, "note");
}

// Running and checking.

const ENDINGS = {
  stopped: "Stopped.",
  "too much output": "Stopped, because the program had written 2 MB.",
};

function setRunning(run, state) {
  running = run;
  byId("run").textContent = run ? "Stop" : "Run";
  byId("check").disabled = run !== null;
  byId("state").textContent = state;
}

async function run() {
  clearConsole();
  byId("result").hidden = true;
  markLine(null);
  let errors = "";
  let wrote = false;
  const current = runner.start(editor.value, {
    write(number, text) {
      wrote = true;
      if (number === 2) errors += text;
      print(text, number === 2 ? "error" : "");
    },
    ask() {
      draw();
      byId("asking").hidden = false;
      byId("state").textContent = "Waiting for input";
      byId("answer").focus();
    },
    input: Runner.canAsk() ? undefined : byId("given").value,
  });
  setRunning(current, "Running");
  let ended;
  try {
    ended = await current.ended;
  } catch (error) {
    note(`The interpreter failed: ${error.message}`);
  }
  if (running !== current) return;
  setRunning(null, "");
  byId("asking").hidden = true;
  if (ENDINGS[ended]) note(ENDINGS[ended]);
  else if (ended === "end" && !wrote) note("The program ended and wrote nothing.");
  const missing = missingInBrowser(errors);
  if (missing) note(missing);
  draw();
  markLine(errorLine(errors));
}

function markLine(line) {
  if (line === wrongLine) return;
  wrongLine = line;
  showProgram();
}

function answer(text) {
  if (!running) return;
  if (text !== null) print(`${text}\n`, "typed");
  draw();
  byId("answer").value = "";
  byId("asking").hidden = true;
  byId("state").textContent = "Running";
  running.answer(text === null ? null : `${text}\n`);
}

function showResult(good, message, details = []) {
  const box = byId("result");
  box.className = good ? "good" : "bad";
  const list = details.flatMap(([name, value]) =>
    [make("dt", "", name), make("dd", "", value)]);
  box.replaceChildren(make("p", "", ...message), ...(list.length > 0 ? [make("dl", "", ...list)] : []));
  box.hidden = false;
}

async function checkTask() {
  const checked = lesson;
  let stopped = false;
  let current = null;
  clearConsole();
  byId("result").hidden = true;
  markLine(null);
  setRunning({ stop() { stopped = true; current?.stop(); } }, "Checking");
  const mine = running;
  let result;
  try {
    result = await check((program, input = "") => {
      const texts = ["", ""];
      if (stopped) return { output: "", errors: "", ended: "stopped" };
      current = runner.start(program, {
        write: (number, text) => { texts[number - 1] += text; },
        input,
        limit: 10_000,
      });
      return current.ended.then((ended) => ({ output: texts[0], errors: texts[1], ended }));
    }, checked, editor.value);
  } catch (error) {
    result = { failure: error.message };
  }
  if (running !== mine) return;
  setRunning(null, "");
  if (result.passed) {
    saved.change(checked.name, { done: true });
    showContents();
    const link = make("a", "", "Go on to the next lesson");
    link.href = byId("next").href;
    showResult(true, ["Done. ", link]);
    return;
  }
  const input = result.input === undefined ? [] : [["Input", result.input.trimEnd() || "(empty)"]];
  if (result.failure) showResult(false, [`The check failed: ${result.failure}`]);
  else if (result.ended === "late") {
    showResult(false, ["Your program had not ended after ten seconds."], input);
  } else if (result.ended === "stopped") byId("result").hidden = true;
  else if (result.ended) {
    markLine(errorLine(result.errors));
    const why = ENDINGS[result.ended] ?? "Your program ended with an error.";
    showResult(false, [why], [...input, ...(result.errors ? [["Error", result.errors.trimEnd()]] : [])]);
  } else {
    const shown = (line) => (line === undefined ? "(no such line)" : line || "(empty line)");
    showResult(false, [`Not yet. Line ${result.line} of the output differs.`],
      [...input, ["Yours", shown(result.yours)], ["Expected", shown(result.expected)]]);
  }
}

// The start.

async function text(name) {
  const response = await fetch(new URL(name, import.meta.url));
  if (!response.ok) throw new Error(`${name}: ${response.status}`);
  return response.text();
}

async function start() {
  const [list] = await Promise.all([text("lessons/lessons.txt"), loadHighlighter()]);
  parts = await Promise.all(readList(list).map(async ({ title, lessons }) => ({
    title,
    lessons: await Promise.all(lessons.map(async (name) =>
      readLesson(name, await text(`lessons/${name}.md`)))),
  })));
  byId("given-label").hidden = Runner.canAsk();
  byId("run").addEventListener("click", () => (running ? running.stop() : run()));
  byId("check").addEventListener("click", checkTask);
  byId("reset").addEventListener("click", () => {
    saved.change(lesson.name, { program: undefined });
    editor.value = lesson.program;
    wrongLine = null;
    showProgram();
  });
  byId("contents-button").addEventListener("click", () => openContents(byId("contents").hidden));
  byId("asking").addEventListener("submit", (event) => {
    event.preventDefault();
    answer(byId("answer").value);
  });
  byId("end-input").addEventListener("click", () => answer(null));
  editor.addEventListener("keydown", typed);
  editor.addEventListener("input", () => {
    wrongLine = null;
    saved.change(lesson.name, { program: editor.value });
    showProgram();
  });
  addEventListener("hashchange", open);
  open();
  await runner.load();
  if (!running) byId("state").textContent = "";
}

start().catch((error) => {
  byId("state").textContent = `The tutorial did not load: ${error.message}`;
});
