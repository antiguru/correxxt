import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { runInNewContext } from "node:vm";
import { pathToFileURL } from "node:url";

const path = resolve(process.argv[2]);
const { loadCorrexxt, RexxError } = await import(pathToFileURL(resolve(path, "index.js")));
const wasmBytes = await readFile(resolve(path, "correxxt_session.wasm"));

// Run the guide as a separate host. Only relocate its import to the package under test.
const guide = await readFile(new URL("../docs/embedding.md", import.meta.url), "utf8");
const examples = Array.from(guide.matchAll(/^```js\r?\n([\s\S]*?)^```/gm), match => match[1]);
assert.equal(examples.length, 2, "the guide has synchronous and asynchronous Node examples");
function checkGreeting(example, name, input = "") {
  assert.ok(example.includes('"./target/npm/index.js"'), "the guide imports the local build");
  const entry = pathToFileURL(resolve(path, "index.js")).href;
  const source = example.replace('"./target/npm/index.js"', () => JSON.stringify(entry));
  const greeting = execFileSync(process.execPath, ["--input-type=module", "--eval", source], {
    input, encoding: "utf8", timeout: 30_000,
  });
  assert.equal(greeting, `Hello, ${name}\n`);
}
checkGreeting(examples[0], "Ada");

// The reactor relies on wasm-ld's stack-first layout. Its first global is
// the mutable i32 stack pointer, initialized to the reserved stack size.
// A recoverable 11.1 alone would not distinguish a smaller linker stack.
function initialStackPointer(data) {
  let at = 8; // Wasm magic and version.
  function leb() {
    let value = 0, shift = 0;
    for (;;) {
      assert.ok(at < data.length && shift < 35, "complete LEB128");
      const byte = data[at++];
      value += (byte & 127) * 2 ** shift;
      if (byte < 128) return value;
      shift += 7;
    }
  }
  while (at < data.length) {
    const section = data[at++];
    const length = leb();
    const end = at + length;
    if (section === 6) { // Global section.
      assert.ok(leb() > 0, "the reactor has a stack-pointer global");
      assert.deepEqual([...data.subarray(at, at + 3)], [0x7f, 1, 0x41]);
      at += 3; // i32, mutable, i32.const.
      const pointer = leb();
      assert.equal(data[at], 0x0b); // End of the initializer.
      return pointer;
    }
    at = end;
  }
  assert.fail("the reactor has no global section");
}
assert.equal(initialStackPointer(wasmBytes), 1280 * 1024, "reserved reactor stack");
const module = await WebAssembly.compile(wasmBytes);
const output = [];
const diagnostics = [];
const rx = await loadCorrexxt({
  stdin: "typed line\n",
  env: { CORREXXT_JS_TEST_VALUE: "from-js" },
  files: { "/answer.rex": "use arg x; return x + 1" },
  stdout: text => output.push(text),
  stderr: text => diagnostics.push(text),
});
const other = await loadCorrexxt({ module });
rx.register("greet", name => `Hello ${name}!`);
assert.equal(rx.runRexx("return greet('Ada')"), "Hello Ada!");
// The symbol's spelling is normalized at registration and at lookup, even
// where a literal call preserves the lower-case bytes.
rx.register("MiXeD", () => "case-folded");
assert.equal(rx.runRexx("return 'mixed'()"), "case-folded");
for (const name of ["a.b", "a!b", "a?b", "!leading", "?leading", ".leading"]) {
  rx.register(name, () => name);
  assert.equal(rx.runRexx(`return ${name}()`), name);
  assert.equal(rx.runRexx(`return '${name}'()`), name);
}
for (const invalid of ["", "bad name", "path/name", "1leading", 1]) {
  assert.throws(() => rx.register(invalid, () => ""), /expected a routine name/);
}
assert.throws(() => rx.register("greet", 1), /expected a function/);
assert.equal(rx.runRexx("return greet('Ada')"), "Hello Ada!");
let scalarCalls = 0;
rx.register("scalaronly", () => { scalarCalls++; return "called"; });
assert.throws(() => rx.runRexx("return scalaronly(.array~new)"), error =>
  error instanceof RexxError && error.major === 40 && error.minor === 1);
assert.equal(scalarCalls, 0);
assert.equal(rx.runRexx("return scalaronly('001')"), "called");
assert.equal(scalarCalls, 1);
rx.register("hostvoid", () => undefined);
assert.equal(rx.runRexx("call hostvoid; return 'called'"), "called");
assert.throws(() => rx.runRexx("return hostvoid()"), error =>
  error instanceof RexxError && error.major === 44 && error.minor === 1);
rx.register("greet", (...args) => {
  assert.deepEqual(args, [undefined, null, Uint8Array.of(255)]);
  return args[2];
});
assert.deepEqual(rx.runRexx("return greet(,.nil,'ff'x)"), Uint8Array.of(255));
rx.register("fail", () => { throw new Error("oops"); });
assert.throws(() => rx.runRexx("return fail()"), error =>
  error instanceof RexxError && error.condition === "SYNTAX" &&
  error.major === 40 && error.minor === 1);
assert.throws(() => other.runRexx("return greet()"), RexxError);
rx.register("nested", () => rx.runRexx("return 2"));
assert.throws(() => rx.runRexx("return nested()"), RexxError);
assert.equal(rx.runRexx("parse pull line; return line"), "typed line");
assert.equal(rx.runRexx("return value('CORREXXT_JS_TEST_VALUE',,'ENVIRONMENT')"), "from-js");
assert.equal(other.runRexx("return value('CORREXXT_JS_TEST_VALUE',,'ENVIRONMENT')"), "");
assert.equal(rx.runRexx("call value 'CORREXXT_JS_TEST_VALUE','changed','ENVIRONMENT'; return value('CORREXXT_JS_TEST_VALUE',,'ENVIRONMENT')"), "changed");
assert.equal(other.runRexx("return value('CORREXXT_JS_TEST_VALUE',,'ENVIRONMENT')"), "");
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
assert.throws(() => { names.at = "bad"; }, /use send/);
assert.equal(names.at(3), "Mary");
const empty = rx.runRexx("return .array~new");
assert.equal(empty.send("DIMENSION"), "0");
assert.deepEqual(empty.toJs(), []);
empty.send("APPEND", "first");
assert.equal(empty.send("DIMENSION"), "1");
assert.deepEqual(empty.toJs(), ["first"]);
empty.destroy();
const emptyOf = rx.runRexx("return .array~of()");
assert.deepEqual(emptyOf.toJs(), []);
emptyOf.destroy();
const matrix = rx.runRexx("return .array~new(2,3)");
assert.equal(matrix.send("DIMENSION"), "2");
assert.throws(() => matrix.toJs(), /one-dimensional Array/);
matrix.destroy();
names.send("REMOVE", 2);
assert.deepEqual(names.toJs(), ["Ada", , "Mary"]);
const echo = rx.newRoutine("echo", "use arg x; return x");
assert.equal(echo(null), null);
assert.equal(echo(true), "1");
assert.equal(echo(false), "0");
assert.equal(echo("001\0ü"), "001\0ü");
assert.deepEqual(echo(Uint8Array.of(255, 0)), Uint8Array.of(255, 0));
assert.equal(echo("a".repeat(200000)), "a".repeat(200000));
assert.equal(rx.runRexx("return arg(1,'O') arg(2,'E')", undefined, ""), "1 1");
assert.equal(rx.runRexx("say 'hello'"), undefined);
assert.deepEqual(output, ["hello\n"]);
rx.runRexx(".error~lineout('diagnostic')");
assert.equal(diagnostics.join(""), "diagnostic\n");
assert.throws(() => other.runRexx("nop", "staged", names), /foreign/);
assert.equal(other.runRexx("return arg()"), "0");
assert.throws(() => rx.runRexx("return 1/0"), error =>
  error instanceof RexxError && error.condition === "SYNTAX" && error.major === 42 &&
  error.minor === 3 && error.message.includes("42.3"));
assert.throws(() => rx.runRexx("if"), RexxError);
assert.throws(() => names.send("NO_SUCH_METHOD"), RexxError);
assert.equal(square(7), "49");
// Both existing command-module stack-margin witnesses must also recover
// under the reactor's host entry on its separately linked stack.
const stackError = error => error instanceof RexxError &&
  error.condition === "SYNTAX" && error.major === 11 && error.minor === 1;
assert.throws(() => rx.runRexx(`call down
return 'unreached'
down: interpret "call down"`), stackError);
assert.throws(() => rx.runRexx(`table = .directory~new
table~a = 1
table~setMethod("ALL", .table~method("SUPPLIER"))
return table~all`), stackError);
assert.equal(square(8), "64");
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

// Explicit disposal covers both handles and sessions. The fallback name is
// the same one the package uses on hosts without the well-known symbol.
const dispose = Symbol.dispose ?? Symbol.for("Symbol.dispose");
const disposed = await loadCorrexxt({ module });
const object = disposed.runRexx("return .array~of(1)");
object[dispose]();
assert.throws(() => object.send("AT", 1), /released/);
disposed[dispose]();
assert.throws(() => disposed.runRexx("nop"), /closed/);

// Exercise registration and unregister deterministically instead of relying
// on when the host decides to collect an unreachable JavaScript object.
const originalRegistry = globalThis.FinalizationRegistry;
const registries = [];
class TestFinalizationRegistry {
  constructor(callback) {
    this.callback = callback;
    this.tokens = new Map();
    registries.push(this);
  }
  register(_target, id, token) { this.tokens.set(token, id); }
  unregister(token) { return this.tokens.delete(token); }
  collectOne() {
    const [[token, id]] = this.tokens;
    this.tokens.delete(token);
    this.callback(id);
  }
}
globalThis.FinalizationRegistry = TestFinalizationRegistry;
try {
  const session = await loadCorrexxt({ module });
  const registry = registries.at(-1);
  const explicit = session.runRexx("return .array~new");
  assert.equal(registry.tokens.size, 1);
  explicit.destroy();
  assert.equal(registry.tokens.size, 0);
  const collected = session.runRexx("return .array~new");
  assert.equal(registry.tokens.size, 1);
  // The fake collector keeps the test's proxy alive solely to inspect the
  // release; a real collector invokes this callback only once it is gone.
  registry.collectOne();
  assert.throws(() => collected.send("SIZE"), RexxError);
  session.destroy();
} finally {
  globalThis.FinalizationRegistry = originalRegistry;
}

// Observe the actual positive-duration blocking wait, not a wall-clock
// speed threshold that depends on runner load. Also test the fallback for
// a host that exposes SharedArrayBuffer but declines blocking waits.
const originalWait = Atomics.wait;
const waits = [];
Atomics.wait = (...args) => {
  waits.push(args[3]);
  return originalWait(...args);
};
try {
  const session = await loadCorrexxt({ module });
  assert.equal(session.runRexx("call syssleep 0.01; return 'slept'"), "slept");
  assert.ok(waits.some(milliseconds => milliseconds > 0), "WASI sleep must block");
  session.destroy();
} finally {
  Atomics.wait = originalWait;
}
Atomics.wait = () => { throw new TypeError("blocking is unavailable"); };
try {
  const session = await loadCorrexxt({ module });
  assert.equal(session.runRexx("call syssleep 0.001; return 'slept'"), "slept");
  session.destroy();
} finally {
  Atomics.wait = originalWait;
}

// JS.CLS runs in the same in-memory filesystem as the caller's program.
const bridge = await loadCorrexxt({ module });
const run = source => bridge.runRexx(source + "\n::requires '/JS.CLS'");
const counter = {
  total: 1, secret: 9,
  add(n) { this.total = Number(this.total) + Number(n); return this.total; },
  echo(...args) { return args[0]; },
  hidden() { return { secret: 1 }; },
  check(...args) {
    assert.deepEqual(args, ["001", null, undefined, Uint8Array.of(255), ""]);
    return true;
  },
  get broken() { throw new Error("broken"); },
};
const access = { read: ["total", "broken"], write: ["total"], call: ["add", "echo", "hidden", "check"] };
const revoke = bridge.expose("counter", counter, access);
for (const name of ["jsBind", "jsUnbind", "jsReference", "jsMembers", "jsInvoke"]) {
  assert.throws(() => bridge.register(name.toLowerCase(), () => "wrong"), /reserved/);
}
assert.throws(() => bridge.expose("counter", {}, {}), /already exposed/);
assert.throws(() => bridge.expose("alias", counter, {}), /already exposed/);
assert.throws(() => bridge.expose("badTarget", null, {}), /expected a name and an object/);
assert.throws(() => bridge.expose("badTarget", 1, {}), /expected a name and an object/);
assert.throws(() => bridge.expose("badList", {}, { read: "value" }), /expected a list/);
bridge.expose("fixed", Object.freeze({ n: 1 }), { write: ["n"] });
assert.throws(() => run("return .js~object('fixed')~set('n', 2)"), e =>
  e instanceof RexxError && e.major === 40 && e.minor === 1);
assert.throws(() => run("return .js~object('counter')~call('echo', .array~new)"), e =>
  e instanceof RexxError && e.major === 93 && e.minor === 900);
bridge.runRexx("call directory '/tmp'");
const override = await loadCorrexxt({ module, files: { "/JS.CLS": "::routine customBridge public\n return 'custom'" } });
assert.equal(override.runRexx("return customBridge()\n::requires '/JS.CLS'"), "custom");
override.destroy();

access.read.push("secret");
const first = run("return .js~object('counter')");
const second = run("return .js~object('counter')");
assert.equal(first.call("add", 2), "3");
assert.equal(second.get("total"), "3");
second.set("total", "007");
assert.equal(counter.total, "007");
assert.equal(first.call("check", "001", null, undefined, Uint8Array.of(255), ""), "1");
assert.deepEqual(first.call("echo", Uint8Array.of(255)), Uint8Array.of(255));
assert.equal(first.call("echo", second).get("total"), "007");
for (const name of ["secret", "constructor", "broken", "add"]) {
  assert.throws(() => first.get(name), RexxError);
}
assert.throws(() => first.call("hidden"), RexxError);
assert.throws(() => run("return jsInvoke(1,'get','secret','')"), RexxError);
assert.throws(() => bridge.expose("bad", {}, { read: ["__proto__"] }), TypeError);
assert.throws(() => run("return .js~object('globalThis')"), RexxError);
assert.equal(first.call("add", 2), "9");
revoke();
bridge.expose("counter", counter, access);
revoke();
assert.throws(() => second.get("total"), RexxError);
assert.equal(run("return .js~object('counter')~get('total')"), "9");
bridge.destroy();
assert.throws(() => first.get("total"), /released/);
assert.throws(() => bridge.expose("test", {}, {}), /closed/);

// A host API keeps an actual function and can call it after runRexx returns.
const events = await loadCorrexxt({ module });
let notify;
const button = {
  on(fn) { notify = fn; },
  off(fn) { assert.equal(fn, notify); },
  immediate(fn) { fn(); },
};
events.expose("button", button, { call: ["on", "off", "immediate"] });
const subscribe = count => events.runRexx(`
  use arg count
  listener = .js~callback(.handler~new, "clicked", count)
  .js~object("button")~call("on", listener)
  return listener
  ::requires "/JS.CLS"
  ::class handler
  ::method init
    expose clicks
    clicks = 0
  ::method clicked
    expose clicks
    clicks += 1
    return clicks arg()
`, count);
let received;
events.register("recordClick", value => { received = value; });
const quiet = events.runRexx(`
  listener = .js~callback(.observer~new, "receive")
  .js~object("button")~call("on", listener)
  return listener
  ::requires "/JS.CLS"
  ::class observer
  ::method receive
    call recordClick arg(1)
`);
assert.equal(notify("payload"), undefined);
assert.equal(received, "payload");
quiet.release();
const sub = subscribe(null);
assert.equal(notify("hello", 1), "1 2");
assert.equal(notify(), "2 0");
const source = events.runRexx("return .js~object('button')\n::requires '/JS.CLS'");
assert.throws(() => source.call("immediate", sub), RexxError);
source.call("off", sub);
sub.release();
assert.throws(() => notify(), /released Rexx callback/);
assert.throws(() => source.call("off", sub), RexxError);
subscribe(0);
assert.equal(notify({ type: "click" }), "1 0");

// A listener may start an activity that needs the JS class guard. Release
// the listener inside that activity; the in-flight pair must stay live.
events.expose("b", { n: 27 }, { read: ["n"] });
assert.throws(() => subscribe("not-a-count"), e => e instanceof RexxError && e.major === 40);
const active = events.runRexx(`
  listener = .js~callback(.worker~new, "go")
  .local~listener = listener
  .js~object("button")~call("on", listener)
  return listener
  ::requires "/JS.CLS"
  ::class worker
  ::method go
    m = self~start("work")
    return m~result
  ::method work unguarded
    n = .js~object("b")~get("n")
    .local~listener~release
    return n
`);
assert.equal(notify(), "27");
assert.throws(() => notify(), /released/);
active.destroy();
const activeUnknown = events.runRexx(`
  listener = .js~callback(.worker~new, "go")
  .js~button~on(listener)
  return listener
  ::requires "/JS.CLS"
  ::class worker
  ::method go
    m = self~start("work")
    return m~result
  ::method work unguarded
    return .js~b~n
`);
assert.equal(notify(), "27");
activeUnknown.release();
activeUnknown.destroy();
subscribe(0);
events.destroy();
assert.throws(() => notify(), /released Rexx callback/);

// Releasing a listener must also drop the Rexx target, not just disconnect
// the JavaScript function. The listener is the target's only remaining root.
const lifetime = await loadCorrexxt({ module });
const retained = lifetime.runRexx(`
  .local["TARGET_UNINITS"] = 0
  return .js~callback(.target~new, "go")
  ::requires "/JS.CLS"
  ::class target
  ::method go
    return 1
  ::method uninit
    .local["TARGET_UNINITS"] += 1
`);
const collected = () => lifetime.runRexx(`
  call gc "force"
  call gc "force"
  return .local["TARGET_UNINITS"]
`);
assert.equal(collected(), "0", "a bound listener roots its target");
retained.release();
assert.equal(collected(), "1", "release drops the listener's target");
retained.destroy();
lifetime.destroy();

// Exercise the missing-feature path even on a JSPI-capable test runner.
const suspending = WebAssembly.Suspending;
try {
  WebAssembly.Suspending = undefined;
  await assert.rejects(loadCorrexxt({ module, async: true }), /Promise Integration/);
  const sync = await loadCorrexxt({ module });
  sync.register("rejectMe", async () => { throw new Error("host failure"); });
  assert.throws(() => sync.runRexx("return rejectMe()"), RexxError);
  assert.equal(sync.runRexx("return 17"), "17");
  assert.throws(() => sync.runRexx(
    'return .js~queuedCallback(.nil,"go")\n::requires "JS.CLS"'), RexxError);
  sync.destroy();
} finally {
  WebAssembly.Suspending = suspending;
}

if (!suspending || !WebAssembly.promising) {
  console.log("SKIP: WebAssembly JSPI is not available; async tests did not run");
  if (process.env.CI) throw new Error("CI requires JSPI for async package tests");
}
if (suspending && WebAssembly.promising) {
  console.log("Running async JSPI package tests");
  checkGreeting(examples[1], "Grace", "Grace\n");
  globalThis.FinalizationRegistry = TestFinalizationRegistry;
  const session = await loadCorrexxt({
    module, async: true, files: { "/async.rex": "return lookup(41)" },
  });
  globalThis.FinalizationRegistry = originalRegistry;
  const registry = registries.at(-1);
  const held = await session.runRexx("return .array~of(1)");
  let calls = 0;
  session.register("lookup", value => new Promise(resolve => {
    calls++;
    setTimeout(() => resolve(Number(value) + 1), 0);
  }));
  assert.equal(await session.callProgram("/async.rex"), "42");
  assert.equal(calls, 1);
  const routine = await session.newRoutine("lookup.rex", "return lookup(arg(1))");
  assert.equal(await routine(6), "7");
  let tick = false;
  setTimeout(() => { tick = true; }, 0);
  await session.runRexx("call SysSleep 0.01");
  assert.equal(tick, true);
  const list = await session.runRexx("return .array~of(1,lookup(2))");
  assert.deepEqual(await list.toJs(), ["1", "3"]);
  list.destroy();
  session.expose("service", { async getData() { return "found"; } }, { call: ["getData"] });
  const service = await session.runRexx("return .js~object('service')\n::requires '/JS.CLS'");
  assert.equal(await service.send("call", "getData"), "found");
  let gets = 0;
  const thenable = { get then() { gets++; return resolve => resolve("thenable"); } };
  session.register("thenable", () => thenable);
  assert.equal(await session.runRexx("return thenable()"), "thenable");
  assert.equal(gets, 1);
  session.register("foreignPromise", () => runInNewContext("Promise.resolve('foreign')"));
  assert.equal(await session.runRexx("return foreignPromise()"), "foreign");
  session.expose("promises", {
    thenable() { return { then(resolve) { resolve("object thenable"); } }; },
    foreign() { return runInNewContext("Promise.resolve('object foreign')"); },
  }, { call: ["thenable", "foreign"] });
  const promises = await session.runRexx("return .js~object('promises')\n::requires '/JS.CLS'");
  assert.equal(await promises.send("call", "thenable"), "object thenable");
  assert.equal(await promises.send("call", "foreign"), "object foreign");
  const failures = [];
  globalThis.FinalizationRegistry = TestFinalizationRegistry;
  const queued = await loadCorrexxt({ module, async: true, onEventError: e => failures.push(e) });
  globalThis.FinalizationRegistry = originalRegistry;
  const queueRegistry = registries.at(-1);
  const seen = [];
  let emit, other, gate, entered;
  const end = () => new Promise(resolve => setTimeout(resolve, 0));
  queued.register("record", value => { seen.push(value); });
  queued.register("hold", () => {
    entered.resolve();
    return gate.promise;
  });
  queued.expose("source", {
    bind(a, b) { emit = a; other = b; },
    async forward() { await emit("nested"); return "accepted"; },
    async forwardOther() { await other("shutdown"); return "accepted"; },
  }, { call: ["bind", "forward", "forwardOther"] });
  await queued.runRexx(`
    h = .handler~new
    .local~first = .js~queuedCallback(h, "go")
    .js~source~bind(.local~first, .js~queuedCallback(h, "go", 1))
    ::requires "JS.CLS"
    ::class handler
    ::method init
      expose n
      n = 0
    ::method go
      expose n
      use strict arg value
      n += 1
      call record n":"value
      if value == "hold" then call hold
      if value == "bad" then raise syntax 93.900 array("failed")
      if value == "release" then .local~first~release
      return self
  `);
  const block = async () => {
    gate = Promise.withResolvers();
    entered = Promise.withResolvers();
    assert.equal(emit("hold"), undefined);
    await entered.promise;
  };
  await block();
  other("bad", {}); // The limit applies before scalar validation.
  const data = new Uint8Array([65]);
  emit(data);
  data[0] = 66;
  assert.throws(() => emit({}), /scalar/);
  assert.deepEqual(seen, ["1:hold"]);
  await assert.rejects(queued.runRexx("nop"), /recursive/);
  assert.equal(await session.runRexx("return 42"), "42");
  gate.resolve();
  await end();
  assert.deepEqual(seen, ["1:hold", "2:bad", "3:A"]);
  // Only the dispatch class proxy remains; successful handler results
  // are object handles that must be explicitly released, not left for GC.
  assert.equal(queueRegistry.tokens.size, 1);
  assert.equal(failures.length, 1);
  assert.ok(failures[0] instanceof RexxError);

  await block();
  other("after");
  assert.ok(queued.cancelPending());
  await end();
  assert.equal(failures.length, 2);
  assert.equal(failures[1].major, 40);
  assert.equal(seen.at(-1), "5:after");
  gate.resolve();

  // The host method can await submission without waiting for Rexx.
  assert.equal(await queued.runRexx('return .js~source~forward\n::requires "JS.CLS"'), "accepted");
  // A completed direct call does not give a queued event priority over
  // its awaiting host continuation.
  assert.equal(await queued.runRexx("return 42"), "42");
  await end();
  assert.equal(seen.at(-1), "6:nested");

  await block();
  other("release");
  for (let i = 0; i < 62; i++) emit("discard");
  other("kept");
  assert.throws(() => emit("overflow"), RangeError);
  gate.resolve();
  await end();
  assert.deepEqual(seen.slice(6), ["7:hold", "8:release", "9:kept"]);
  assert.throws(() => emit("later"), /released/);
  assert.equal(await queued.runRexx('return .js~source~forwardOther\n::requires "JS.CLS"'), "accepted");
  await queued.destroy();
  assert.equal(seen.length, 9);
  assert.throws(() => other("later"), /released/);

  const errors = [];
  const fields = ["type", "key"];
  const keys = await loadCorrexxt({
    module, async: true, eventFields: fields, onEventError: e => errors.push(e),
  });
  fields.push("target");
  let pressed, direct;
  keys.expose("keys", {
    bind(a, b) { pressed = a; direct = b; },
  }, { call: ["bind"] });
  const received = [];
  keys.register("receive", (type, key) => { received.push([type, key]); });
  keys.register("pauseKey", () => {
    entered.resolve();
    return gate.promise;
  });
  const keyboard = await keys.runRexx(`
    h = .handler~new
    queued = .js~eventCallback(h, "down", .true)
    .js~keys~bind(queued, .js~eventCallback(h, "down"))
    return queued
    ::requires "JS.CLS"
    ::class handler
    ::method down
      use strict arg event
      if event~key == "B" then do
        if priorEvent(.local~saved) <> 40 then raise syntax 93.900 array("old event was readable")
      end
      .local~saved = event
      if event~key == "A" then call pauseKey
      call receive event~type, event~key
      if event~key == "B" then return event~get("target")
      return event~get("key")
    ::routine priorEvent
      use strict arg old
      signal on syntax
      return old~get("key")
    syntax:
      return rc
  `);
  const stale = () => assert.rejects(keys.runRexx("return .local~saved~key"),
    error => error instanceof RexxError && error.major === 40);
  const keyDown = key => ({
    type: "keydown", key, get target() { throw new Error("unexpected getter"); },
  });
  assert.equal(await direct(keyDown("D")), "D");
  assert.equal(await direct(keyDown(null)), null);
  await stale();
  assert.throws(() => direct(keyDown({})), /scalar/);
  gate = Promise.withResolvers();
  entered = Promise.withResolvers();
  const firstKey = keyDown("A");
  pressed(firstKey);
  await entered.promise;
  const secondKey = keyDown("B");
  pressed(secondKey);
  firstKey.key = secondKey.key = "changed";
  gate.resolve();
  await end();
  assert.deepEqual(received, [["keydown", "D"], ["keydown", null], ["keydown", "A"], ["keydown", "B"]]);
  assert.equal(errors.length, 1);
  assert.equal(errors[0].major, 40);
  await stale(); // Failure revoked the same wrapper that succeeded before the denied get.
  gate = Promise.withResolvers();
  entered = Promise.withResolvers();
  pressed(keyDown("A"));
  await entered.promise;
  assert.ok(keys.cancelPending());
  await end();
  assert.equal(errors.length, 2);
  await stale();
  gate.resolve();
  await keyboard.send("release");
  assert.throws(() => pressed(keyDown("C")), /released/);
  await stale();
  await keys.destroy();

  let asyncNotify;
  session.expose("asyncButton", { on(fn) { asyncNotify = fn; } }, { call: ["on"] });
  const asyncListener = await session.runRexx(`
    listener = .js~callback(.handler~new, "go")
    .js~object("asyncButton")~call("on", listener)
    return listener
    ::requires "/JS.CLS"
    ::class handler
    ::method go
      return lookup(4)
  `);
  assert.equal(await asyncNotify(), "5");
  const delivered = asyncNotify();
  await assert.rejects(session.runRexx("return 'later'"), /recursive/);
  assert.equal(await delivered, "5");
  // While a host read is pending, an event must refuse, rather than queue.

  session.register("failAsync", async () => { throw new Error("failed"); });
  assert.equal(await session.runRexx(
    "signal on syntax; call failAsync; return 'missed'; syntax: return rc"), "40");
  assert.equal(await session.runRexx("return 'recovered'"), "recovered");

  // Only another activity in this session can release the caller. Its
  // SysSleep deadline must also wake the scheduler before the Promise.
  let release;
  session.register("waitHere", () => new Promise(resolve => {
    const timer = setTimeout(() => resolve("stalled"), 10000);
    release = () => { clearTimeout(timer); resolve("released"); };
  }));
  session.register("releaseIt", () => release());
  assert.equal(await session.runRexx(`
    job = .worker~new~start("work")
    value = waitHere()
    return value job~result
    ::class worker
    ::method work
      call SysSleep 0.01
      call releaseIt
      return "done"
  `), "released done");

  // The worker stays runnable. Its timer can fire only if the scheduler
  // gives the event loop a turn before the worker returns.
  let fired = false;
  session.register("startTimer", () => {
    setTimeout(() => { fired = true; release(); }, 0);
  });
  session.register("timerFired", () => fired ? 1 : 0);
  assert.equal(await session.runRexx(`
    job = .worker~new~start("work")
    value = waitHere()
    return value job~result
    ::class worker
    ::method work
      call startTimer
      do i = 1 to 1000000
        if i // 100 = 0 then if timerFired() then return "tick"
      end
      return "starved"
  `), "released tick");

  // Both workers must enter before either can complete. Resume the second
  // first and catch its rejection in that worker's own activation.
  const pair = `
    a = .worker~new~start("work", "a")
    b = .worker~new~start("work", "b")
    return a~result b~result
    ::class worker
    ::method work
      use arg key
      signal on syntax
      return key || rendezvous(key)
      syntax: return key || rc
  `;
  const waits = new Map();
  session.register("rendezvous", key => new Promise((resolve, reject) => {
    waits.set(key, { resolve, reject });
    if (waits.size === 2) {
      waits.get("b").reject(new Error("failed b"));
      waits.get("a").resolve("ok");
    }
  }));
  const watchdog = setTimeout(() => session.cancelPending(), 10000);
  try {
    assert.equal(await session.runRexx(pair), "aok b40");
  } finally {
    clearTimeout(watchdog);
  }
  waits.clear();
  let notify;
  const arrived = new Promise(resolve => { notify = resolve; });
  session.register("rendezvous", key => new Promise(resolve => {
    waits.set(key, resolve);
    if (waits.size === 2) notify();
  }));
  const both = session.runRexx(pair);
  const deadline = setTimeout(notify, 10000);
  await arrived;
  clearTimeout(deadline);
  assert.equal(waits.size, 2);
  assert.equal(session.cancelPending(), true);
  assert.equal(session.cancelPending(), false);
  assert.equal(await both, "a40 b40");
  for (const resolve of waits.values()) resolve("late");

  let complete;
  session.register("pending", () => new Promise(resolve => { complete = resolve; }));
  const dropped = await session.runRexx("return .array~of('drop')");
  const waiting = session.runRexx("return pending()");
  assert.throws(() => asyncNotify(), /recursive/);
  dropped.destroy();
  assert.throws(() => dropped.send("SIZE"), /released/);
  registry.collectOne();
  await assert.rejects(session.runRexx("nop"), /recursive/);
  assert.throws(() => session.destroy(), /recursive/);
  const independent = await loadCorrexxt({ module });
  assert.equal(independent.runRexx("return 12"), "12");
  independent.destroy();
  assert.equal(session.cancelPending(), true);
  await assert.rejects(waiting, error => error instanceof RexxError && error.major === 40);
  await assert.rejects(held.send("SIZE"), RexxError);
  assert.equal(session.cancelPending(), false);
  const late = complete;
  const again = session.runRexx("return pending()");
  late("late");
  complete("fresh");
  assert.equal(await again, "fresh");
  const asyncDispose = Symbol.asyncDispose ?? Symbol.for("Symbol.asyncDispose");
  await session[asyncDispose]();
  await assert.rejects(session.runRexx("nop"), /closed/);
  assert.throws(() => asyncNotify(), /released Rexx callback/);
}

// JS.CLS translates ordinary messages. Explicit access disambiguates names.
const page = await loadCorrexxt({ module });
const title = { textContent: "before", foo: 1, Foo: 2, "a b": "space" };
const doc = {
  getElementById(id) { return id === "title" ? title : null; },
  lookup() { return this === doc; },
};
page.expose("document", doc, { call: ["getElementById", "lookup"] });
page.expose("pageTitle", title, { read: ["textContent", "foo", "Foo", "a b"], write: ["textContent"] });
const rex = source => page.runRexx(source + "\n::requires '/JS.CLS'");
assert.equal(rex(`
  heading = .js~document~getElementById("title")
  heading~textContent = "after"
  return .js~pageTitle~textContent
`), "after");
assert.equal(title.textContent, "after");
assert.equal(rex("return .js~document~lookup"), "1");
assert.equal(rex("return .js~document~getElementById('missing')"), null);
assert.throws(() => rex("return .js~pageTitle~foo"), /Ambiguous JS name FOO/);
assert.equal(rex("return .js~pageTitle~get('Foo')"), "2");
assert.equal(rex("return .js~pageTitle~get('a b')"), "space");
assert.throws(() => rex("return .js~document~secret"), error =>
  error instanceof RexxError && error.major === 97 && error.message.includes('Method "SECRET"'));
assert.throws(() => rex("return .js~unknownName"), RexxError);
assert.throws(() => rex(".js~pageTitle~foo = 8"), RexxError);
assert.equal(title.foo, 1);
assert.throws(() => rex("return .js~pageTitle(1)"), e =>
  e instanceof RexxError && e.major === 93 && e.minor === 902);
assert.throws(() => rex("return .js~pageTitle~textContent(1)"), e =>
  e instanceof RexxError && e.major === 97);

page.expose("Document", { title }, { read: ["title"] });
assert.throws(() => rex("return .js~document"), /Ambiguous JS name DOCUMENT/);
assert.equal(rex('return .js~object("Document")~title~textContent'), "after");
page.destroy();

// A result grant belongs to its path, even if another path reaches the
// same object with broader permissions. Direct requests use that grant too.
for (const async of WebAssembly.promising ? [false, true] : [false]) {
  const session = await loadCorrexxt({ module, async });
  const run = source => session.runRexx(source + "\n::requires '/JS.CLS'");
  const denied = fn => assert.rejects(async () => fn(), e => e instanceof RexxError && e.major === 40);
  // Revocation during a call prevents new derived authority, not the
  // already-permitted return of a copyable value.
  for (const [value, expected] of [["answer", "answer"], [null, null], [undefined, null]]) {
    const remove = session.expose("selfrevoking", {
      finish() {
        const answer = () => { remove(); return value; };
        return async ? Promise.resolve().then(answer) : answer();
      },
    }, { call: ["finish"] });
    const target = await run("return .js~selfrevoking");
    assert.equal(await target.send("finish"), expected);
    await denied(() => target.send("finish"));
    target.destroy();
  }
  const removeCollision = session.expose("collision", { release: () => "host method" },
    { call: ["release"] });
  assert.equal(await run('return .js~collision~call("release")'), "host method");
  await denied(() => run("return .js~collision~release"));
  removeCollision();
  assert.throws(() => session.expose("bad", {}, { call: ["a", { name: "a", result: {} }] }), /duplicate/);
  assert.throws(() => session.expose("bad", {}, { write: [{ name: "a", result: {} }] }), /invalid/);
  const element = { textContent: "before", secret: "hidden", child: { n: 42 } };
  const read = { read: ["textContent"] };
  const edit = { read: ["textContent", { name: "child", result: { read: ["n"] } }],
    write: ["textContent"] };
  let announce;
  async function lookup(message = "") {
    const ready = new Promise(resolve => { announce = resolve; });
    const result = run("return .js~doc~lookup" + message);
    const resolve = await Promise.race([ready, result]);
    return { result, resolve };
  }
  const host = {
    find(id) { return id === "title" ? element : null; },
    get current() { return element; },
    lookup() { return new Promise(resolve => announce(resolve)); },
  };
  const revoke = session.expose("doc", host, {
    call: ["find", { name: "lookup", result: edit }],
    read: [{ name: "current", result: read }],
  });
  const removeEditor = session.expose("editor", { find: host.find }, {
    call: [{ name: "find", result: edit }],
  });
  read.write = ["textContent"]; // Permissions are fixed at exposure.
  assert.throws(() => session.register("jsRelease", () => {}), /reserved/);
  assert.throws(() => session.expose("bad", {}, { read: [{ name: "a", result: {
    call: ["constructor"],
  } }] }), /invalid/);
  await denied(() => run("return .js~doc~find('title')"));
  await denied(() => run(".js~doc~release"));
  assert.equal(await run("return .js~editor~find('missing')"), null);
  const id = await run(`
    a = .js~editor~find("title")
    do 100
      b = .js~editor~find("title")
      if b~handle \\== a~handle then return "leak"
    end
    a~textContent = "after"
    if b~textContent \\== "after" then return "wrong object"
    return b~handle
  `);
  assert.match(id, /^\d+$/);
  assert.equal(element.textContent, "after");
  const child = await run("return .js~editor~find('title')~child");
  assert.equal(await child.send("n"), "42");
  const view = await run("return .js~doc~current~handle");
  assert.notEqual(view, id);
  // A separate, broader grant must not replace the narrower result grant.
  const revokeNamed = session.expose("named", element, { read: ["secret"] });
  assert.equal(await run("return .js~doc~current~handle"), view);
  await denied(() => run("return .js~doc~current~get('secret')"));
  assert.equal(await run("return .js~named~secret"), "hidden");
  revokeNamed();
  await denied(() => run(`return jsInvoke(${view},'set','textContent','S41')`));
  await denied(() => run(`return jsInvoke(${id},'get','secret','')`));
  assert.equal(element.textContent, "after");
  await run(".js~editor~find('title')~release");
  await denied(() => child.send("n"));
  child.destroy();
  const fresh = await run("return .js~editor~find('title')~handle");
  assert.notEqual(fresh, id);
  await denied(() => run(`return jsInvoke(${id},'get','textContent','')`));
  removeEditor();
  await denied(() => run(`return jsInvoke(${fresh},'get','textContent','')`));
  assert.equal(await run("return .js~doc~current~textContent"), "after");
  if (async) {
    const pending = await lookup("~textContent");
    pending.resolve(element);
    assert.equal(await pending.result, "after");
    const before = await lookup("~handle");
    before.resolve(element);
    const priorId = Number(await before.result);
    const cancelled = await lookup();
    assert.equal(session.cancelPending(), true);
    await denied(() => cancelled.result);
    cancelled.resolve({});
    await new Promise(resolve => setTimeout(resolve, 0));
    const after = await lookup("~handle");
    after.resolve({});
    assert.equal(Number(await after.result), priorId + 1, "a cancelled result allocated no handle");
    const late = await lookup();
    revoke();
    late.resolve(element);
    await denied(() => late.result);
  } else revoke();
  await denied(() => run(`return jsInvoke(${view},'get','textContent','')`));
  await session.destroy();
}

// Exercise the result budget without thousands of interpreter entries.
{
  const { objectTable } = await import(pathToFileURL(resolve(path, "objects.js")));
  const table = objectTable();
  const revoke = table.expose("factory", { make: () => ({}) }, { call: [{ name: "make", result: {} }] });
  const make = () => table.invoke(table.reference("factory"), "call", "make", "").slice(1);
  const first = make();
  for (let i = 1; i < 4096; i++) make();
  assert.throws(make, /too many retained/);
  table.release(first);
  assert.notEqual(make(), first);
  revoke();
  table.expose("factory", { make: () => ({}) }, { call: [{ name: "make", result: {} }] });
  const last = make();
  table.clear();
  assert.throws(() => table.describe(last), /released/);
}

// Bulk copies create a single session handle. Inspect the test registry
// even on a rejected nested copy, without waiting for garbage collection.
for (const async of WebAssembly.promising ? [false, true] : [false]) {
  globalThis.FinalizationRegistry = TestFinalizationRegistry;
  const session = await loadCorrexxt({ module, async });
  globalThis.FinalizationRegistry = originalRegistry;
  const registry = registries.at(-1);
  const copy = object => object.toJs({ deep: true });
  const rejected = (value, error) => assert.rejects(async () => session.toRexx(value), error);
  const row = {
    name: "Ada", Name: "Grace", omitted: undefined, ["__proto__"]: "data",
    amount: "9007199254740993.10", bytes: Uint8Array.of(0xff, 0, 1), "": null,
  };
  const input = [row, , null, undefined, row, [], {}, 42n, true, 3.5, "☀", ,];
  const root = await session.toRexx(input);
  assert.equal(registry.tokens.size, 1);
  row.name = "local";
  row.bytes[0] = 2;
  assert.equal(await session.runRexx(`
    use arg rows
    if rows[1]["name"] \\== "Ada" then return "wrong"
    if rows[1]["Name"] \\== "Grace" then return "wrong case"
    if rows[1]~hasIndex("omitted") then return "present"
    if rows~hasIndex(2) | rows~hasIndex(4) then return "filled"
    if \\rows~hasIndex(3) | rows[3] \\== .nil then return "missing"
    rows[1]["name"] = "edited"
    return rows[5]["name"]
  `, root), "Ada");
  const result = await copy(root);
  assert.equal(registry.tokens.size, 1);
  assert.equal(result.length, input.length);
  for (const index of [1, 3, 11]) assert.equal(index in result, false);
  assert.equal(result[2], null);
  assert.equal(Object.getPrototypeOf(result[0]), null);
  assert.equal(result[0].__proto__, "data");
  assert.equal(result[0].Name, "Grace");
  assert.equal(result[0].name, "edited");
  assert.equal(result[0].amount, "9007199254740993.10");
  assert.equal(result[0][""], null);
  assert.deepEqual(result[0].bytes, Uint8Array.of(255, 0, 1));
  assert.deepEqual(result.slice(5, 11), [[], Object.create(null), "42", "1", "3.5", "☀"]);
  result[0].name = "local";
  assert.equal((await copy(root))[0].name, "edited");
  assert.equal(row.name, "local");
  const shallow = await root.toJs();
  assert.equal(await shallow[0].send("AT", "name"), "edited");
  for (const ref of [shallow[0], shallow[4], shallow[5], shallow[6]]) ref.destroy();
  await rejected([root], /plain record/);
  root.destroy();
  assert.equal(registry.tokens.size, 0);

  const cycle = [];
  cycle.push({ cycle });
  await rejected(cycle, /cyclic/);
  await rejected([{ bad: Symbol() }], /plain record/);
  await rejected([new Map()], /plain record/);
  await rejected({ get n() { throw new Error("ran getter"); } }, /accessor/);
  await rejected({ ["\uD800"]: "bad" }, /Unicode/);
  await rejected(new Array(16385), /limit/);
  await rejected(["x".repeat(4 * 1024 * 1024)], /limit/);
  let deep = [];
  for (let i = 0; i < 32; i++) deep = [deep];
  await rejected(deep, /limit/);
  assert.equal(registry.tokens.size, 0);

  for (const [source, reason] of [
    ["a = .array~new; a[1] = a; return a", /cyclic/],
    ["return .array~of(.array~new, .object~new)", /unsupported/],
    ["return .array~new(2,2)", /one-dimensional/],
    ["return .array~new(16385)", /limit/],
    ["t = .stringtable~new; t['ff'x] = 1; return t", /UTF-8/],
  ]) {
    const object = await session.runRexx(source);
    await assert.rejects(async () => copy(object), reason);
    object.destroy();
    assert.equal(registry.tokens.size, 0);
  }
  const again = await session.toRexx({ ok: ["recovered"] });
  assert.deepEqual((await copy(again)).ok, ["recovered"]);
  again.destroy();
  await session.destroy();
}
