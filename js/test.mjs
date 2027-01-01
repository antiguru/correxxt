import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const path = resolve(process.argv[2]);
const { loadCorrexxt, RexxError } = await import(pathToFileURL(resolve(path, "index.js")));
const module = await WebAssembly.compile(await readFile(resolve(path, "correxxt_session.wasm")));
const output = [];
const rx = await loadCorrexxt({
  stdin: "typed line\n",
  files: { "/answer.rex": "use arg x; return x + 1" },
  stdout: text => output.push(text),
});
const other = await loadCorrexxt({ module });
rx.register("greet", name => `Hello ${name}!`);
assert.equal(rx.runRexx("return greet('Ada')"), "Hello Ada!");
rx.register("greet", (...args) => {
  assert.deepEqual(args, [undefined, null, Uint8Array.of(255)]);
  return args[2];
});
assert.deepEqual(rx.runRexx("return greet(,.nil,'ff'x)"), Uint8Array.of(255));
rx.register("fail", () => { throw new Error("oops"); });
assert.throws(() => rx.runRexx("return fail()"), RexxError);
assert.throws(() => other.runRexx("return greet()"), RexxError);
rx.register("nested", () => rx.runRexx("return 2"));
assert.throws(() => rx.runRexx("return nested()"), RexxError);
assert.equal(rx.runRexx("parse pull line; return line"), "typed line");
const square = rx.newRoutine("square", "use arg n; return n*n");
assert.equal(square(12), "144");
assert.equal(square(9), "81");
assert.equal(rx.callProgram("/answer.rex", 41), "42");
const names = rx.runRexx("return .array~of('Ada', 'Grace')");
names.append("Mary");
assert.equal(names.at(3), "Mary");
assert.equal(await names, names);
assert.equal(rx.runRexx("use arg a; return a[2]", names), "Grace");
assert.deepEqual(names.toJs(), ["Ada", "Grace", "Mary"]);
names.send("REMOVE", 2);
assert.deepEqual(names.toJs(), ["Ada", , "Mary"]);
const echo = rx.newRoutine("echo", "use arg x; return x");
assert.equal(echo(null), null);
assert.equal(echo("001\0ü"), "001\0ü");
assert.deepEqual(echo(Uint8Array.of(255, 0)), Uint8Array.of(255, 0));
assert.equal(echo("a".repeat(200000)), "a".repeat(200000));
assert.equal(rx.runRexx("return arg(1,'O') arg(2,'E')", undefined, ""), "1 1");
assert.equal(rx.runRexx("say 'hello'"), undefined);
assert.deepEqual(output, ["hello\n"]);
assert.throws(() => other.runRexx("nop", "staged", names), /foreign/);
assert.equal(other.runRexx("return arg()"), "0");
assert.throws(() => rx.runRexx("return 1/0"), error =>
  error instanceof RexxError && error.major === 42 && error.message.includes("42"));
assert.throws(() => rx.runRexx("if"), RexxError);
assert.throws(() => names.send("NO_SUCH_METHOD"), RexxError);
assert.equal(square(7), "49");
const alias = echo(names);
names.destroy();
names.destroy();
assert.throws(() => names.at(1), /released/);
assert.throws(() => echo(names), /released/);
assert.equal(alias.at(1), "Ada");
rx.destroy();
assert.throws(() => square(3), /released/);
assert.throws(() => rx.runRexx("nop"), /closed/);
assert.equal(other.runRexx("return 3"), "3");
other.destroy();
