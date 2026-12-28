// What a run of a lesson's program is given, and how a task is checked. The page and `test.mjs`
// both use it, each with its own way to run a program.

/** The name that a lesson's program has where it runs. */
export const PROGRAM = "/lesson.rex";

/** What the interpreter is started with to run `program`. */
export function invocation(program) {
  return {
    args: ["rexx", PROGRAM],
    env: { TZ: timeZone(new Date()), REXX_HEAP_LIMIT: String(256 * 1024 * 1024) },
    files: { [PROGRAM]: program },
  };
}

/** The offset of `date`'s time zone as POSIX writes it in `TZ`, where west is positive. */
export function timeZone(date) {
  const west = date.getTimezoneOffset();
  const [hours, minutes] = [Math.trunc(Math.abs(west) / 60), Math.abs(west) % 60]
    .map((part) => String(part).padStart(2, "0"));
  return `<${west > 0 ? "-" : "+"}${hours}${minutes}>${west > 0 ? "" : "-"}${hours}:${minutes}`;
}

/** The line that an error report in `text` names in the lesson's program, or null. */
export function errorLine(text) {
  const found = /^Error \d+ running \/lesson\.rex line (\d+):/m.exec(text);
  return found ? Number(found[1]) : null;
}

/** Why a program failed for want of what only an installed interpreter has, or null. */
export function missingInBrowser(errors) {
  if (/^ *\+{3} +"RC\(30\)"/m.test(errors)) {
    return "A browser has no commands to run, so this one was not found.";
  }
  if (/^Error 98\.903:/m.test(errors)) {
    return "A browser cannot load a native library. An installed correxxt can.";
  }
  if (/^Error 43\.1:.*"SYS\w+"/m.test(errors)) {
    return "Some Sys functions call the operating system. Only an installed correxxt has those.";
  }
  return null;
}

/** The lines of `output` that count: no blanks at a line's end, no empty lines at the end. */
function lines(output) {
  return output.trimEnd().split("\n").map((line) => line.trimEnd());
}

/** Whether a run came to its end without an error report of the interpreter's. */
function succeeded({ ended, errors }) {
  return ended === "end" && !/^Error \d+/m.test(errors);
}

/**
 * Checks `program` against the lesson's answer, on each of the lesson's inputs in turn.
 *
 * `run(program, input)` answers `{ output, errors, ended }` for a run of its own, where `ended` is
 * `"end"` for a program that came to its end. The result is `{ passed: true }`, or what went wrong
 * first: `{ passed: false, input, ended, errors }` for a run that failed, and
 * `{ passed: false, input, line, yours, expected }` for a line that differs, either undefined
 * where that output has no such line.
 */
export async function check(run, lesson, program) {
  for (const input of lesson.inputs.length > 0 ? lesson.inputs : [undefined]) {
    const mine = await run(program, input);
    if (!succeeded(mine)) {
      return { passed: false, input, ended: mine.ended, errors: mine.errors };
    }
    const right = await run(lesson.answer, input);
    if (!succeeded(right)) throw new Error(`the answer to ${lesson.name} fails: ${right.errors}`);
    const [yours, expected] = [lines(mine.output), lines(right.output)];
    for (let at = 0; at < Math.max(yours.length, expected.length); at += 1) {
      if (yours[at] !== expected[at]) {
        return { passed: false, input, line: at + 1, yours: yours[at], expected: expected[at] };
      }
    }
  }
  return { passed: true };
}
