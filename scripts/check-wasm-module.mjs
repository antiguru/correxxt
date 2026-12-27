// Runs programs on the interpreter's WebAssembly module and checks what they write.
// Usage: node scripts/check-wasm-module.mjs <correxxt-browser.wasm>
//
// Node's own WASI serves the module here. The programs use what differs on that target: the
// streams, the clock, the scheduler on one thread, the queues without a service and what a host
// without processes and libraries answers.

import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const [, , modulePath, directoryToRunIn] = process.argv;

if (directoryToRunIn) {
  const { WASI } = await import("node:wasi");
  const wasi = new WASI({
    version: "preview1",
    args: ["rexx", "/work/program.rex"],
    env: { TZ: "UTC0" },
    preopens: { "/work": directoryToRunIn },
  });
  const module = await WebAssembly.compile(readFileSync(modulePath));
  process.exit(wasi.start(await WebAssembly.instantiate(module, wasi.getImportObject())));
}

const directory = mkdtempSync(join(tmpdir(), "correxxt-wasm-"));

/**
 * Runs `program` with `input` and answers its two outputs and its exit code. Each has a process of
 * its own, since Node 22's WASI crashes in some runs of several instances one after the other.
 */
function run(program, input = "") {
  writeFileSync(join(directory, "program.rex"), program);
  const { stdout, stderr, status } = spawnSync(
    process.execPath,
    ["--no-warnings", fileURLToPath(import.meta.url), modulePath, directory],
    { input, encoding: "utf8", timeout: 60_000 },
  );
  return { output: stdout, errors: stderr, code: status };
}

const programs = [
  {
    name: "arithmetic, classes and an exit code",
    program: `numeric digits 30
say 2 ** 90 1 / 3
say .array~of("pear", "fig", "apple")~sort~makeString("L", ",")
exit 7`,
    output: "1237940039285380274899124224 0.333333333333333333333333333333\napple,fig,pear\n",
    code: 7,
  },
  {
    name: "input and the queue",
    program: `queue "queued"
pull first
parse linein second
say first second`,
    input: "typed\n",
    output: "QUEUED typed\n",
  },
  {
    name: "a loop over the input ends with it",
    program: `count = 0
do while lines() > 0
  count = count + 1
  say count linein()
end
say "read" count lines() chars()`,
    input: "one\ntwo\n",
    output: "1 one\n2 two\nread 2 0 0\n",
  },
  {
    name: "files",
    program: `file = "/work/data"
call lineout file, "one"
call lineout file, "two"
call lineout file
say linein(file, 2) chars(file) .file~new(file)~length
say sysMkDir("/work/new") .file~new("/work/new")~isDirectory sysRmDir("/work/new")
say sysFileDelete(file) .file~new(file)~exists`,
    output: "two 0 8\n0 1 0\n0 0\n",
  },
  {
    name: "activities, time slices and sleeping",
    program: `counter = .counter~new
messages = .array~new
do worker = 1 to 3
  messages~append(counter~start("work", worker))
end
do message over messages
  say message~result
end
start = time("E")
call sysSleep 0.2
say time("E") - start >= 0.2
::class counter
::method work unguarded
  use arg number
  do i = 1 to 20000; end
  return number * 10`,
    output: "10\n20\n30\n1\n",
  },
  {
    name: "a command and a library, which this target has none of",
    program: `address system "true"
say rc
signal on syntax
call load
exit
syntax: say condition("O")~code
exit
load: return .package~new("p", .array~of('::routine f external "LIBRARY absent f"'))`,
    output: "30\n98.903\n",
  },
  {
    name: "nesting past the stack's end",
    program: `signal on syntax
call down
exit
syntax: say condition("O")~code
exit
down: interpret "call down"`,
    output: "11.1\n",
  },
  {
    name: "a recursion of native methods",
    program: `signal on syntax
table = .directory~new
table~a = 1
table~setMethod("ALL", .table~method("SUPPLIER"))
say table~all
exit
syntax: say condition("O")~code`,
    output: "11.1\n",
  },
  {
    name: "an error report",
    program: "say 1 / 0",
    errors: /^ +1 \*-\* say 1 \/ 0\nError 42 running \/work\/program\.rex line 1:/,
    output: "",
    code: 256 - 42,
  },
];

let failures = 0;
try {
  for (const { name, program, input, output, errors = /^/, code = 0 } of programs) {
    const found = run(program, input);
    if (found.output === output && found.code === code && errors.test(found.errors)) {
      console.log(`ok      ${name}`);
    } else {
      failures += 1;
      console.error(`FAILED  ${name}: ${JSON.stringify(found, null, 2)}`);
    }
  }
} finally {
  rmSync(directory, { recursive: true });
}
process.exitCode = failures === 0 ? 0 : 1;
