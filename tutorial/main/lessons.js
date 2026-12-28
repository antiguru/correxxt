// Reads the lessons: `lessons/lessons.txt` lists them, and each is a Markdown file. The page and
// `test.mjs` both read them here.

/** The blocks that a lesson has once at most. */
const SINGLE = ["program", "typed", "output", "answer"];

/** The parts of the tutorial in order, each with the names of its lessons. */
export function readList(text) {
  const parts = [];
  for (const line of text.split("\n").map((line) => line.trim()).filter(Boolean)) {
    if (line.startsWith("# ")) parts.push({ title: line.slice(2), lessons: [] });
    else if (parts.length === 0) throw new Error(`lessons.txt: ${line} has no part`);
    else parts.at(-1).lessons.push(line);
  }
  return parts;
}

/**
 * A lesson from its Markdown: `title`, `spec` (the page of the specification to read on in, or
 * null), `text`, `task` and `hint` as lists of blocks, and `program`, `typed`, `output`, `answer` and
 * `inputs`, which the README explains.
 *
 * A block of text is `{ kind: "text", text }`, `{ kind: "list", items }` or `{ kind: "code", text }`.
 */
export function readLesson(name, source) {
  const fail = (what) => new Error(`${name}.md: ${what}`);
  const lesson = {
    name, title: null, spec: null, program: null, typed: null, output: null, answer: null,
    inputs: [],
    text: [], task: [], hint: [],
  };
  let section = lesson.text;
  let paragraph = [];
  const endParagraph = () => {
    if (paragraph.length === 0) return;
    const joined = paragraph.join("\n");
    if (paragraph[0].startsWith("* ")) {
      const items = joined.slice(2).split("\n* ").map((item) => item.replace(/\s*\n\s*/g, " "));
      section.push({ kind: "list", items });
    } else {
      section.push({ kind: "text", text: joined.replace(/\s*\n\s*/g, " ") });
    }
    paragraph = [];
  };
  const lines = source.replaceAll("\r\n", "\n").split("\n");
  for (let at = 0; at < lines.length; at += 1) {
    const line = lines[at];
    if (line.startsWith("```")) {
      endParagraph();
      const kind = line.slice(3).trim();
      const end = lines.indexOf("```", at + 1);
      if (end < 0) throw fail(`the ${kind} block has no end`);
      const text = lines.slice(at + 1, end).map((line) => `${line}\n`).join("");
      at = end;
      if (kind === "rexx") section.push({ kind: "code", text });
      else if (kind === "settings") readSettings(lesson, text, fail);
      else if (kind === "input") lesson.inputs.push(text);
      else if (!SINGLE.includes(kind)) throw fail(`no block is called ${kind || "nothing"}`);
      else if (lesson[kind] !== null) throw fail(`a second ${kind} block`);
      else lesson[kind] = text;
    } else if (line.startsWith("# ")) {
      if (lesson.title) throw fail("a second title");
      lesson.title = line.slice(2).trim();
    } else if (line.startsWith("## ")) {
      endParagraph();
      section = { Task: lesson.task, Hint: lesson.hint }[line.slice(3).trim()];
      if (!section) throw fail(`no section is called ${line.slice(3)}`);
    } else if (line.trim() === "") {
      endParagraph();
    } else {
      paragraph.push(line);
    }
  }
  endParagraph();
  if (!lesson.title) throw fail("no title");
  if (lesson.program === null) throw fail("no program");
  if ((lesson.task.length > 0) !== (lesson.answer !== null)) {
    throw fail("a task and an answer belong together");
  }
  return lesson;
}

function readSettings(lesson, text, fail) {
  for (const line of text.split("\n").filter(Boolean)) {
    const [name, value] = line.split(/:\s*/, 2);
    if (name !== "spec" || !value) throw fail(`no setting ${line}`);
    lesson.spec = value;
  }
}

/** The pieces of a line of text: `{ kind: "plain" | "code" | "emphasis", text }`. */
export function inline(text) {
  return text.split(/(`[^`]+`|\*[^*\s][^*]*\*)/).filter(Boolean).map((piece) => {
    if (piece.length > 2 && piece.startsWith("`")) return { kind: "code", text: piece.slice(1, -1) };
    if (piece.length > 2 && piece.startsWith("*")) {
      return { kind: "emphasis", text: piece.slice(1, -1) };
    }
    return { kind: "plain", text: piece };
  });
}
