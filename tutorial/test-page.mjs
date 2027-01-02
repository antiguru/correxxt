// Uses the page as a reader does, in Chrome: node tutorial/test-page.mjs [SCREENSHOT-DIRECTORY]
//
// `CHROME` names the browser, `google-chrome` otherwise. It is driven through the DevTools
// protocol, so the test needs nothing beside Node and Chrome. `ONLY` picks tests by their names.

import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { programIn } from "./page/address.js";

// JS_PACKAGE selects the embedding test instead of the tutorial.
const distribution = process.env.JS_PACKAGE;
const page = new URL("page/", import.meta.url);
const pictures = process.argv[2];
const TYPES = { html: "text/html", js: "text/javascript", css: "text/css", wasm: "application/wasm",
  md: "text/markdown", txt: "text/plain" };

const markdown = (file) => readFileSync(new URL("../" + file, import.meta.url), "utf8");
function guideHtml(heading) {
  const sections = markdown("docs/embedding.md").split(/^## /m);
  const section = sections.find(text => text.split(/\r?\n/, 1)[0] === heading);
  const html = /^```html\r?\n([\s\S]*?)^```/m.exec(section)?.[1];
  if (!html) throw new Error(`docs/embedding.md has no HTML example under ${heading}`);
  return html;
}
const host = guideHtml("WebAssembly");
const form = guideHtml("JavaScript");

// The page as the site has it, under `tutorial/main/`, and under `tutorial/old/` as a browser runs it
// that cannot suspend a module.
const server = createServer((request, response) => {
  const { pathname } = new URL(request.url, "http://host/");
  const [, version, path] = /^\/tutorial\/(main|old)\/(.*)$/.exec(pathname) ?? [];
  try {
    if (distribution && pathname.startsWith("/session/")) {
      const file = pathname.slice("/session/".length);
      if (!file || file === "form.html") {
        response.writeHead(200, { "content-type": TYPES.html });
        response.end(file ? form : "<!doctype html><title>Session</title>");
        return;
      }
      if (!/^[a-z_]+\.(js|wasm)$/.test(file)) throw new Error("bad package path");
      const bytes = file === "test.js"
        ? readFileSync(new URL("../js/test-browser.mjs", import.meta.url))
        : readFileSync(join(distribution, file));
      response.writeHead(200, { "content-type": file.endsWith(".js") ? TYPES.js : TYPES.wasm });
      response.end(bytes);
      return;
    }
    const name = path === "" ? "index.html" : path;
    let body = name === "host.html" ? host : readFileSync(new URL(name, page));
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

/** Opens the playground with `text` in the editor and its IR beside it. */
async function openIr(text) {
  await openPage("main", "playground.html");
  await program(text);
  await click("show-ir");
  await until("document.querySelectorAll('#listing .op').length > 0");
}

/** Presses the stepping button that sends `word`. */
const step = (word) => evaluate(`document.querySelector("[data-step=${word}]").click()`);

/** The row of the first op with this name, and with this source where it opens a clause. */
const rowOf = (name, source = "") => `[...document.querySelectorAll("#listing .op")].find((row) =>
  row.querySelector("b").textContent === "${name}" &&
  (row.querySelector(".source")?.textContent ?? "").includes("${source}"))`;

/** The sources, or the names, of the ops that have the class `name`. */
const marked = (name) => `[...document.querySelectorAll("#listing .op.${name}")].map((row) =>
  (row.querySelector("b").textContent === "Clause" && row.querySelector(".source") ||
    row.querySelector("b")).textContent).join()`;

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
  async "the guide's HTML host runs the command"() {
    await send("Page.navigate", { url: site + "main/host.html" });
    await until("location.pathname.endsWith('/host.html') && " +
      "document.getElementById('output')?.textContent.includes('Exit status')", 15);
    expect("the host output", await shown("output"), "Hello, Ada Lovelace\nExit status: 0");
    await openPage("main");
  },
  async "the guide's playground links run the advertised programs"() {
    const hello = "Hello, Ada\n";
    const pages = {
      "README.md": [hello],
      "docs/user-guide.md": [hello],
      "docs/running.md": ["4\n", hello, hello],
      "docs/embedding.md": [hello, hello, hello],
      "docs/design/architecture.md": [hello, "1E+10\n10000000000\n"],
      "docs/design/tutorial.md": [hello],
    };
    const link = /\]\(https:\/\/antiguru\.github\.io\/correxxt\/playground\/(#program=[^)]+)\)/g;
    const chapters = markdown("docs/SUMMARY.md").matchAll(/\]\(([^)]+\.md)\)/g);
    for (const file of ["README.md", ...Array.from(chapters, ([, path]) => "docs/" + path)]) {
      const text = markdown(file);
      const outputs = pages[file] ?? [];
      const links = [...text.matchAll(link)];
      expect(file + " link count", links.length, outputs.length);
      for (const [i, [, hash]] of links.entries()) {
        const source = programIn(hash);
        const label = file + " link " + (i + 1);
        if (file === "README.md" || file === "docs/user-guide.md") {
          expect(label, source, /^```rexx\r?\n([\s\S]*?)\r?\n```/m.exec(text)?.[1].replaceAll("\r", ""));
        }
        await send("Page.navigate", { url: site + "main/playground.html" + hash });
        await until("location.hash === " + JSON.stringify(hash) + " && " +
          "document.getElementById('program')?.value === " + JSON.stringify(source), 15);
        await idle();
        await click("run");
        await idle();
        expect(label, await shown("output"), outputs[i]);
      }
    }
    await openPage("main");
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
  async "the IR shows what a clause compiles to, its partners and its branches"() {
    await openIr("total = 0\ndo i = 1 to 3\n  if i = 2 then iterate\n  total = total + i * i\nend\n"
      + "say 'Total:' total\nsay twice(4)\nexit\n::routine twice\nreturn 2 * arg(1)\n");
    expect("the bodies", await evaluate("[...document.querySelectorAll('#listing h2')]" +
      ".map((name) => name.textContent).join()"), "main,::ROUTINE TWICE");
    const point = (expression) => evaluate(`(() => { const row = ${expression};
      row.scrollIntoView({ block: "center" });
      row.dispatchEvent(new PointerEvent("pointerover", { bubbles: true })); })()`);
    await point(rowOf("Clause", "do i = 1 to 3"));
    expect("the partner", await evaluate(marked("with")), "do i = 1 to 3,LoopNext");
    expect("the lines", await evaluate("[...document.querySelectorAll('#gutter .with')]" +
      ".map((line) => line.textContent).join()"), "2,5");
    await point(rowOf("ConditionJump"));
    expect("the target", await evaluate(marked("target")), "total = total + i * i");
    expect("the arrows", await evaluate("document.querySelectorAll('#listing path').length"), 1);
    await picture("ir");
    await point(rowOf("LoopNext"));
    expect("where it comes from", await evaluate(marked("origin")), "Escape");
  },
  async "a program of 3,000 lines has its IR listed"() {
    await openPage("main", "playground.html");
    // In one event, as a paste has it: `program` sends two for each line.
    await evaluate(`(() => { const editor = document.getElementById("program");
      editor.value = "if a then say 1; else say 2\\n".repeat(3000);
      editor.dispatchEvent(new Event("input")); })()`);
    await click("show-ir");
    await until("document.querySelectorAll('#listing .op').length > 30000");
    await picture("ir-long");
    await evaluate("[...document.querySelectorAll('#listing .clause')].at(-1).click()");
    expect("the marked line", await evaluate("document.querySelector('#gutter .lit').textContent"),
      "3000");
  },
  async "a program stops at breakpoints and shows its registers and variables"() {
    await openIr("total = 0\ndo i = 1 to 3\n  total = total + i * i\nend\nsay 'Total:' total\n");
    // A breakpoint on line 5, and one on the op that adds.
    await evaluate("document.querySelectorAll('#gutter span')[4].click()");
    await evaluate(`[...document.querySelectorAll('#listing .op')]
      .find((row) => row.textContent.includes("op=+")).querySelector(".at").click()`);
    const stopped = (at) => until(
      `document.getElementById("state").textContent.startsWith("Stopped before op ${at}")`);
    await step("go");
    await stopped(14);
    expect("the variables", await shown("variables"), "I'1'TOTAL'0'");
    expect("the registers", await shown("registers"), "r0'1'r1'3'r2'0'r3'1'r4'1'");
    expect("the line", await evaluate("document.querySelector('#gutter .here').textContent"), "3");
    await step("go");
    await stopped(14);
    await step("op");
    await stopped(15);
    expect("what changed", await evaluate("[...document.querySelectorAll('#values .changed')]" +
      ".map((value) => value.textContent).join()"), "'5'");
    await picture("ir-stopped");
    await evaluate("document.querySelectorAll('#listing .breakpoint .at')[0].click()");
    await step("go");
    await stopped(17);
    expect("the output", await shown("output"), "");
    await step("go");
    await idle();
    expect("the output", await shown("output"), "Total: 14\n");
    await step("over");
    await stopped(0);
    await click("run");
    await idle();
    expect("the output", await shown("output"), "Stopped.\n");
  },
  async "stepping goes into an INTERPRET and a call, and waits for input"() {
    await openIr("interpret 'x = 1; y = 2'\ncall sub\nparse pull line\nexit\nsub: say 'in'\nreturn\n");
    const seen = [];
    for (let clause = 0; clause < 8; clause += 1) {
      await step("clause");
      await until(`/^Stopped/.test(document.getElementById("state").textContent)`);
      seen.push((await shown("state")).replace("Stopped before op ", "").replace(" in calls", ""));
    }
    expect("the stops", seen.join("; "), "0; 0; 3; 4; 10, 1 deep; 11, 1 deep; 15, 1 deep; 6");
    await step("go");
    await until("!document.getElementById('asking').hidden");
    await send("Input.insertText", { text: "line" });
    await enter();
    await idle();
    expect("the output", await shown("output"), "in\nline\n");
    await until("document.querySelectorAll('#listing h2').length === 1");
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
    await openPage("old", "playground.html");
    await click("show-ir");
    await until("document.querySelectorAll('#listing .op').length > 0");
    expect("stepping", await evaluate("document.querySelector('[data-step]').disabled"), true);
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
    await click("show-ir");
    await until("document.querySelectorAll('#listing .op').length > 0");
    expect("the width with the IR", await evaluate("document.documentElement.scrollWidth"), 390);
    await step("clause");
    await until("document.getElementById('state').textContent.startsWith('Stopped')");
    await step("clause");
    await until("document.getElementById('state').textContent === 'Stopped before op 2'");
    expect("the listing's height",
      await evaluate("document.getElementById('listing').clientHeight > 200"), true);
    await picture("phone-ir");
    await send("Emulation.clearDeviceMetricsOverride");
  },
};

async function testSession() {
  await send("Page.navigate", { url: new URL("/session/", site).href });
  await until("document.title === 'Session'");
  await evaluate(`Promise.race([
    import("/session/test.js").then(() => true),
    new Promise((_, fail) => setTimeout(() => fail(Error("session test timed out")), 30000)),
  ])`);
}

async function testForm() {
  await send("Page.navigate", { url: new URL("/session/form.html", site).href });
  await until("document.getElementById('greet')?.disabled === false", 15);
  await click("greet");
  expect("the first greeting", await shown("result"), "Hello, Ada");
  await evaluate("document.getElementById('name').value = 'Grace'");
  await click("greet");
  expect("the next greeting", await shown("result"), "Hello, Grace");
  await click("stop");
  await evaluate("document.getElementById('name').value = 'Lin'");
  await evaluate("document.getElementById('greet').dispatchEvent(new Event('click'))");
  expect("the greeting after disconnect", await shown("result"), "Hello, Grace");
}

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
  if (!distribution) await openPage("main");
  const selected = distribution ? {
    "JS.CLS handles browser events": testSession,
    "the guide's form handles clicks in Rexx": testForm,
  } : tests;
  for (const [name, test] of Object.entries(selected)) {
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
