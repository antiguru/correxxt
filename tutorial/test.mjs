// Runs every lesson as the page does: node tutorial/test.mjs [LESSON ...]
//
// A lesson fails where its program does not write what its `output` block says, where its answer
// does not run or writes something else the second time, where the program it starts with already
// passes the check, or where it names a page that the specification lacks.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { check, invocation } from "./page/engine.js";
import { readLesson, readList } from "./page/lessons.js";
import { Wasi } from "./page/wasi.js";

const page = new URL("page/", import.meta.url);
const read = (name) => readFileSync(new URL(name, page), "utf8");
const module = await WebAssembly.compile(readFileSync(new URL("correxxt.wasm", page)));

async function run(program, input = "") {
  const texts = ["", ""];
  const decoders = [1, 2].map(() => new TextDecoder());
  const given = [new TextEncoder().encode(input)];
  await new Wasi({
    ...invocation(program),
    write: (number, bytes) => {
      texts[number - 1] += decoders[number - 1].decode(bytes, { stream: true });
    },
    readInput: () => given.shift() ?? null,
    sleep: (milliseconds) => {
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, milliseconds);
    },
  }).run(module);
  return { output: texts[0], errors: texts[1], ended: "end" };
}

/** What is wrong with the lesson, or null. */
async function problem(lesson) {
  if (lesson.spec) {
    const file = lesson.spec.replace(/#.*$/, "").replace(/\.html$/, ".md");
    if (!existsSync(new URL(`../spec/src/${file}`, import.meta.url))) {
      return `the specification has no page ${lesson.spec}`;
    }
  }
  const first = await run(lesson.program, lesson.typed ?? "");
  const written = first.output + first.errors;
  if (lesson.output !== null && written !== lesson.output) {
    return `the program writes\n${written}and the output block says\n${lesson.output}`;
  }
  if (lesson.output === null) return `no output block. The program writes\n${written}`;
  if (lesson.answer === null) return null;
  const answer = await check(run, lesson, lesson.answer);
  if (!answer.passed) return `the answer does not pass its own check: ${JSON.stringify(answer)}`;
  const start = await check(run, lesson, lesson.program);
  return start.passed ? "the task is done before the reader changes anything" : null;
}

const names = readList(read("lessons/lessons.txt")).flatMap(({ lessons }) => lessons);
const files = readdirSync(new URL("lessons/", page)).filter((name) => name.endsWith(".md"));
const wanted = process.argv.slice(2);
let failures = 0;
for (const file of files.filter((file) => !names.includes(file.slice(0, -3)))) {
  console.error(`${file} is not in lessons.txt`);
  failures += 1;
}
for (const name of names.filter((name) => wanted.length === 0 || wanted.includes(name))) {
  let found;
  try {
    found = await problem(readLesson(name, read(`lessons/${name}.md`)));
  } catch (error) {
    found = error.message;
  }
  if (found) {
    console.error(`${name}: ${found}`);
    failures += 1;
  }
}
for (const name of wanted.filter((name) => !names.includes(name))) {
  console.error(`no lesson is called ${name}`);
  failures += 1;
}
console.log(failures === 0 ? "every lesson works" : `${failures} failed`);
process.exitCode = failures === 0 ? 0 : 1;
