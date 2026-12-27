// The tutorial: shows a lesson, keeps what the reader types and checks the tasks.

import { linkTo } from "./address.js";
import { check } from "./engine.js";
import { inline, readLesson, readList } from "./lessons.js";
import { Workbench, byId, coloured, endingOf, make } from "./workbench.js";

const bench = new Workbench(byId("work"), (program) => {
  // Without a program of the reader's, a lesson that changes shows its new one.
  saved.change(lesson.name, { program: program === lesson.program ? undefined : program });
});
const checkButton = bench.addButton("check", "Check", checkTask);
bench.addButton("to-playground", "Open in the playground", () => {
  location.href = linkTo(bench.program, location.href);
}, { aside: true });

let parts = [];
let lesson = null;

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
  ["Playground", "playground.html"],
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
  lesson = lessons[at];
  document.title = `${lesson.title} - correxxt tutorial`;
  goTo(byId("previous"), lessons[at - 1]);
  goTo(byId("next"), lessons[at + 1]);
  showLesson(parts.find((part) => part.lessons.includes(lesson)));
  showContents();
  openContents(false);
  checkButton.hidden = lesson.answer === null;
  bench.open(saved.read(lesson.name).program ?? lesson.program, lesson.program);
  window.scrollTo(0, 0);
}

async function checkTask() {
  const checked = lesson;
  let stopped = false;
  let current = null;
  bench.clear();
  bench.markError("");
  bench.setRunning({ stop() { stopped = true; current?.stop(); } }, "Checking");
  const mine = bench.running;
  let result;
  try {
    result = await check((program, input = "") => {
      const texts = ["", ""];
      if (stopped) return { output: "", errors: "", ended: "stopped" };
      current = bench.runner.start(program, {
        write: (number, text) => { texts[number - 1] += text; },
        input,
        limit: 10_000,
      });
      return current.ended.then((ended) => ({ output: texts[0], errors: texts[1], ended }));
    }, checked, bench.program);
  } catch (error) {
    result = { failure: error.message };
  }
  if (bench.running !== mine) return;
  bench.setRunning(null, "");
  if (result.passed) {
    saved.change(checked.name, { done: true });
    showContents();
    const link = make("a", "", "Go on to the next lesson");
    link.href = byId("next").href;
    bench.showResult(true, ["Done. ", link]);
    return;
  }
  const input = result.input === undefined ? [] : [["Input", result.input.trimEnd() || "(empty)"]];
  if (result.failure) bench.showResult(false, [`The check failed: ${result.failure}`]);
  else if (result.ended === "late") {
    bench.showResult(false, ["Your program had not ended after ten seconds."], input);
  } else if (result.ended && result.ended !== "stopped") {
    bench.markError(result.errors);
    const errors = result.errors ? [["Error", result.errors.trimEnd()]] : [];
    bench.showResult(false, [endingOf(result.ended)], [...input, ...errors]);
  } else if (!result.ended) {
    const shown = (line) => (line === undefined ? "(no such line)" : line || "(empty line)");
    bench.showResult(false, [`Not yet. Line ${result.line} of the output differs.`],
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
  const [list] = await Promise.all([text("lessons/lessons.txt"), bench.load()]);
  parts = await Promise.all(readList(list).map(async ({ title, lessons }) => ({
    title,
    lessons: await Promise.all(lessons.map(async (name) =>
      readLesson(name, await text(`lessons/${name}.md`)))),
  })));
  byId("contents-button").addEventListener("click", () => openContents(byId("contents").hidden));
  addEventListener("hashchange", open);
  open();
  await bench.loadInterpreter();
}

start().catch((error) => {
  byId("state").textContent = `The tutorial did not load: ${error.message}`;
});
