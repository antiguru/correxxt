// Uses the page as a reader does, in Chrome: node tutorial/test-page.mjs [SCREENSHOT-DIRECTORY]
//
// `CHROME` names the browser, `google-chrome` otherwise. It is driven through the DevTools
// protocol, so the test needs nothing beside Node and Chrome. `ONLY` picks tests by their names.

import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";

const page = new URL("page/", import.meta.url);
const pictures = process.argv[2];
const TYPES = { html: "text/html", js: "text/javascript", css: "text/css", wasm: "application/wasm",
  md: "text/markdown", txt: "text/plain" };

// The page as the site has it, under `tutorial/main/`, and under `tutorial/old/` as a browser runs it
// that cannot suspend a module.
const server = createServer((request, response) => {
  const { pathname } = new URL(request.url, "http://host/");
  const [, version, path] = /^\/tutorial\/(main|old)\/(.*)$/.exec(pathname) ?? [];
  try {
    const name = path === "" ? "index.html" : path;
    let body = readFileSync(new URL(name, page));
    if (version === "old" && name === "wasi.js") {
      const asked = 'return "Suspending" in WebAssembly && "promising" in WebAssembly;';
      if (!body.includes(asked)) throw new Error("wasi.js asks in another way");
      body = String(body).replace(asked, "return false;");
    }
    response.writeHead(200, { "content-type": TYPES[name.split(".").pop()] ?? "text/plain" });
    response.end(body);
  } catch {
    response.writeHead(404);
    response.end();
  }
});
await new Promise((listening) => server.listen(0, "127.0.0.1", listening));
const site = `http://127.0.0.1:${server.address().port}/tutorial/`;

const profile = mkdtempSync(join(tmpdir(), "tutorial-chrome-"));
const chrome = spawn(process.env.CHROME ?? "google-chrome", [
  "--headless=new", "--no-sandbox", "--disable-gpu", "--no-first-run", "--remote-debugging-port=0",
  `--user-data-dir=${profile}`, "about:blank",
], { stdio: ["ignore", "ignore", "pipe"] });
const endpoint = await new Promise((found, failed) => {
  let log = "";
  chrome.on("error", failed);
  chrome.on("exit", () => failed(new Error(`Chrome ended: ${log}`)));
  chrome.stderr.on("data", (data) => {
    log += data;
    const line = /DevTools listening on (ws:\S+)/.exec(log);
    if (line) found(line[1]);
  });
});

const socket = new WebSocket(endpoint);
await new Promise((opened) => { socket.onopen = opened; });
const waiting = new Map();
let session;
let calls = 0;
const problems = [];
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  if (message.id) {
    const { resolve, reject } = waiting.get(message.id);
    waiting.delete(message.id);
    if (message.error) reject(new Error(message.error.message));
    else resolve(message.result);
  } else if (message.method === "Runtime.exceptionThrown") {
    const { exceptionDetails } = message.params;
    problems.push(exceptionDetails.exception?.description ?? exceptionDetails.text);
  }
};
const send = (method, params = {}, sessionId = session) => new Promise((resolve, reject) => {
  calls += 1;
  waiting.set(calls, { resolve, reject });
  socket.send(JSON.stringify({ id: calls, method, params, sessionId: sessionId ?? undefined }));
});

/** What `expression` is in the page. */
async function evaluate(expression) {
  const { result, exceptionDetails } =
    await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? "it failed");
  return result.value;
}

/** Waits until `expression` holds in the page. */
async function until(expression, seconds = 60) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end;) {
    if (await evaluate(expression)) return;
    await new Promise((later) => setTimeout(later, 25));
  }
  const seen = await evaluate("document.body?.innerText");
  throw new Error(`the page never came to: ${expression}\n${seen}`);
}

const click = (id) => evaluate(`document.getElementById("${id}").click()`);
const shown = (id) => evaluate(`document.getElementById("${id}").textContent`);
const idle = () => until("document.getElementById('run').textContent === 'Run' && " +
  "document.getElementById('state').textContent === ''");

async function openPage(version, file = "") {
  await send("Page.navigate", { url: `${site}${version}/${file}` });
  await until(`location.pathname === "/tutorial/${version}/${file}" && ` +
    "!!document.getElementById('program')?.value");
  await idle();
}

async function lesson(name) {
  await evaluate(`location.hash = "${name}"`);
  await until("!document.getElementById('run').disabled && " +
    `localStorage && document.querySelector('#contents [aria-current]')?.hash === "#${name}"`);
}

/** Puts `program` into the editor as typing does. */
async function program(text) {
  await evaluate("document.getElementById('program').select()");
  await evaluate("document.getElementById('program').focus()");
  await send("Input.insertText", { text });
}

async function enter(modifiers = 0) {
  const event = { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, modifiers, text: "\r" };
  await send("Input.dispatchKeyEvent", { type: "keyDown", ...event });
  await send("Input.dispatchKeyEvent", { type: "keyUp", ...event });
}

function expect(what, found, wanted) {
  if (wanted instanceof RegExp ? wanted.test(found) : found === wanted) return;
  throw new Error(`${what} is ${JSON.stringify(found)}, not ${wanted}`);
}

async function picture(name) {
  if (!pictures) return;
  const { data } = await send("Page.captureScreenshot");
  writeFileSync(join(pictures, `${name}.png`), Buffer.from(data, "base64"));
}

const tests = {
  async "a program runs and its output shows"() {
    await lesson("say");
    await click("run");
    await idle();
    expect("the output", await shown("output"), /^Rexx runs in this page\.\n/);
    await picture("say");
  },
  async "input is asked for where the program reads it"() {
    await lesson("ask");
    await click("run");
    for (const line of ["Ada", "soup"]) {
      await until("!document.getElementById('asking').hidden");
      expect("the focus", await evaluate("document.activeElement.id"), "answer");
      if (line === "soup") await picture("ask");
      await send("Input.insertText", { text: line });
      await enter();
      await until("document.getElementById('answer').value === ''");
    }
    await idle();
    expect("the output", await shown("output"),
      "What is your name?\nAda\nHello, Ada!\nAnd what do you like to eat?\nsoup\nSOUP it is.\n");
  },
  async "a loop over the input asks for each line, until the input ends"() {
    await program("do while lines() > 0; parse pull line; say '['line']'; end; say 'over'");
    await enter(2);
    await until("!document.getElementById('asking').hidden");
    await send("Input.insertText", { text: "one" });
    await enter();
    await until("document.getElementById('output').textContent.includes('[one]') && " +
      "!document.getElementById('asking').hidden");
    await click("end-input");
    await idle();
    expect("the output", await shown("output"), "one\n[one]\nover\n");
  },
  async "an error marks its line"() {
    await lesson("errors");
    await click("run");
    await idle();
    expect("the marked line", await evaluate("document.querySelector('#gutter .wrong').textContent"),
      "3");
    await picture("errors");
  },
  async "an endless loop stops, and the next program runs"() {
    await lesson("until");
    await program("say 'before'\ndo forever; end");
    await click("run");
    await until("document.getElementById('output').textContent.includes('before')");
    expect("the button", await shown("run"), "Stop");
    await click("run");
    await idle();
    expect("the output", await shown("output"), "before\nStopped.\n");
    await program("do forever; say 'more'; end");
    await click("run");
    await idle();
    expect("the output", await shown("output"), /more\nStopped, because .* 2 MB\.\n$/);
    await program("say 'after'");
    await click("run");
    await idle();
    expect("the output", await shown("output"), "after\n");
  },
  async "a task is checked, and what was done is kept"() {
    await lesson("if");
    await click("check");
    await until("!document.getElementById('result').hidden");
    expect("the result", await shown("result"), /Line 1 of the output differs/);
    await picture("not-yet");
    await program("pull n\nsay word('negative zero positive', 2 + sign(n))");
    await click("check");
    await until("document.getElementById('result').className === 'good'");
    await send("Page.reload");
    await until("document.getElementById('progress')?.textContent.startsWith('1 of')");
    expect("the program", await evaluate("document.getElementById('program').value"), /sign\(n\)/);
    await click("contents-button");
    await picture("done");
  },
  async "what a browser lacks is named"() {
    await lesson("next");
    await program("'ls'");
    await click("run");
    await idle();
    expect("the output", await shown("output"), /A browser has no commands to run/);
    await program("call SysFileTree '*', 'found.'");
    await click("run");
    await idle();
    expect("the output", await shown("output"), /Only an installed correxxt has those/);
  },
  async "the playground opens a lesson's program and links to it"() {
    const text = "/* 100% (a+b) *~ 'ä' */\nsay 'from a link' 1 + 1\n";
    await lesson("say");
    await program(text);
    await click("to-playground");
    await until("location.pathname.endsWith('/playground.html') && " +
      "document.getElementById('program')?.value.includes('from a link')");
    await idle();
    expect("the program", await evaluate("document.getElementById('program').value"), text);
    expect("the message", await shown("message"), /came with a link/);
    expect("the output", await shown("output"), "");
    await picture("playground-link");
    await click("run");
    await idle();
    expect("the output", await shown("output"), "from a link 2\n");
    await click("copy-link");
    await until("document.getElementById('copy-link').textContent === 'Copied'");
    const link = await evaluate("navigator.clipboard.readText()");
    expect("the link", link, /\/tutorial\/main\/playground\.html#program=[\w%.-]+$/);
    expect("the address", link, await evaluate("location.href"));
    await program("say 'edited'");
    await until("location.hash === '#program=say%20%27edited%27'");
    expect("the message is gone", await evaluate("document.getElementById('message').hidden"), true);
  },
  async "the playground starts without a link, and says so of a broken one"() {
    await openPage("main", "playground.html");
    await click("run");
    await idle();
    expect("the output", await shown("output"), /^This is REXX-ooRexx/);
    await picture("playground");
    await evaluate("location.hash = 'program=%E4%zz'");
    await until("document.getElementById('message').textContent.includes('cannot be read')");
    await openPage("main");
  },
  async "an older browser takes the whole input before the run"() {
    await openPage("old");
    await lesson("ask");
    await click("reset");
    await evaluate("document.getElementById('given').value = 'Ada\\nsoup\\n'");
    await click("run");
    await idle();
    expect("the output", await shown("output"),
      "What is your name?\nHello, Ada!\nAnd what do you like to eat?\nSOUP it is.\n");
    await picture("older-browser");
    await program("call sysSleep 0.1\nsay 'slept'\ndo forever; end");
    await click("run");
    await until("document.getElementById('output').textContent.includes('slept')");
    await click("run");
    await idle();
    expect("the output", await shown("output"), "slept\nStopped.\n");
    await openPage("main");
  },
  async "the page fits a phone"() {
    await send("Emulation.setDeviceMetricsOverride",
      { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    await lesson("select");
    expect("the page's width", await evaluate("document.documentElement.scrollWidth"), 390);
    await picture("phone");
    await openPage("main", "playground.html");
    expect("the playground's width", await evaluate("document.documentElement.scrollWidth"), 390);
    await picture("phone-playground");
    await send("Emulation.clearDeviceMetricsOverride");
  },
};

let failures = 0;
try {
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  ({ sessionId: session } = await send("Target.attachToTarget", { targetId, flatten: true }));
  await send("Runtime.enable");
  await send("Page.enable");
  await send("Emulation.setFocusEmulationEnabled", { enabled: true });
  await send("Browser.grantPermissions",
    { permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] }, null);
  await send("Emulation.setDeviceMetricsOverride",
    { width: 1360, height: 860, deviceScaleFactor: 1, mobile: false });
  await openPage("main");
  for (const [name, test] of Object.entries(tests)) {
    if (!name.includes(process.env.ONLY ?? "")) continue;
    try {
      await test();
      if (problems.length > 0) throw new Error(problems.splice(0).join("\n"));
      console.log(`ok      ${name}`);
    } catch (error) {
      failures += 1;
      console.error(`FAILED  ${name}: ${error.message}`);
    }
  }
} finally {
  chrome.removeAllListeners("exit");
  const ended = new Promise((resolve) => { chrome.on("exit", resolve); });
  chrome.kill();
  await ended;
  server.close();
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
process.exit(failures === 0 ? 0 : 1);
