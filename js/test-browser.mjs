// Runs in the browser alongside the built package. Test a real DOM receiver,
// a listener kept after the initial call, and a Promise inside its method.
import { loadCorrexxt } from "./index.js";

const button = document.createElement("button");
const failures = [];
const session = await loadCorrexxt({
  async: true, eventFields: ["type", "key"], onEventError: error => failures.push(error),
});
const labels = [];
session.expose("button", button, {
  call: ["addEventListener", "removeEventListener"],
  write: ["textContent"],
});
session.register("label", n => new Promise(resolve => {
  labels.push(n);
  setTimeout(() => resolve("Click " + n), 0);
}));

const listener = await session.runRexx(`
  listener = .js~callback(.counter~new, "clicked", 0)
  .js~button~addEventListener("click", listener)
  return listener

  ::requires "JS.CLS"
  ::class counter
  ::method init
    expose count
    count = 0
  ::method clicked
    expose count
    count += 1
    .js~button~textContent = label(count)
`);

for (let n = 1; n <= 2; n++) {
  const changed = new Promise(resolve => {
    const observer = new MutationObserver(() => {
      observer.disconnect();
      // Let the Rexx callback return before dispatching another event.
      setTimeout(resolve, 0);
    });
    observer.observe(button, { childList: true });
  });
  button.click();
  await changed;
  if (button.textContent !== "Click " + n) throw new Error("wrong button text");
}

await session.runRexx(`
  use arg listener
  .js~button~removeEventListener("click", listener)
  listener~release
  ::requires "JS.CLS"
`, listener);
button.click();
await new Promise(resolve => setTimeout(resolve, 0));
if (labels.join() !== "1,2") throw new Error("listener still active");
// Two more clicks arrive before the first handler receives its label.
const firstLabel = Promise.withResolvers();
const clicked = Promise.withResolvers();
const complete = Promise.withResolvers();
const queuedLabels = [];
session.register("queuedLabel", n => {
  queuedLabels.push(n);
  if (n === "1") {
    clicked.resolve();
    return firstLabel.promise;
  }
  if (n === "3") setTimeout(complete.resolve, 0);
  return n;
});
const queuedListener = await session.runRexx(`
  listener = .js~queuedCallback(.counter~new, "clicked", 0)
  .js~button~addEventListener("click", listener)
  return listener
  ::requires "JS.CLS"
  ::class counter
  ::method init
    expose n
    n = 0
  ::method clicked
    expose n
    n += 1
    .js~button~textContent = queuedLabel(n)
`);
button.click();
await clicked.promise;
button.click();
button.click();
if (queuedLabels.join() !== "1") throw new Error("reentered busy listener");
firstLabel.resolve("1");
await complete.promise;
if (queuedLabels.join() !== "1,2,3" || button.textContent !== "3") throw new Error("lost click");
await session.runRexx(`
  use arg listener
  .js~button~removeEventListener("click", listener)
  listener~release
  ::requires "JS.CLS"
`, queuedListener);

// Snapshot both keyboard events during dispatch. The first wrapper is
// usable after a wait and expires when the denied read fails that handler.
const keyGate = Promise.withResolvers();
const keyEntered = Promise.withResolvers();
const keyDone = Promise.withResolvers();
const keys = [];
session.register("keyWait", () => {
  keyEntered.resolve();
  return keyGate.promise;
});
session.register("keyRead", (type, key) => {
  keys.push([type, key]);
  if (keys.length === 2) setTimeout(keyDone.resolve, 0);
});
const keyboard = await session.runRexx(`
  listener = .js~eventCallback(.keys~new, "pressed", .true)
  .js~button~addEventListener("keydown", listener)
  return listener
  ::requires "JS.CLS"
  ::class keys
  ::method pressed
    use strict arg event
    if event~key == "A" then do
      .local~saved = event
      call keyWait
    end
    call keyRead event~type, event~key
    if event~key == "A" then return event~get("target")
`);
button.dispatchEvent(new KeyboardEvent("keydown", { key: "A" }));
await keyEntered.promise;
button.dispatchEvent(new KeyboardEvent("keydown", { key: "B" }));
keyGate.resolve();
await keyDone.promise;
if (keys.join() !== "keydown,A,keydown,B") throw new Error("lost key");
if (failures.length !== 1 || failures[0].major !== 40) throw new Error("target accessible");
const expired = await session.runRexx(`
  signal on syntax
  return .local~saved~key
  syntax: return rc
`);
if (expired !== "40") throw new Error("event survived a failed handler");
await session.runRexx(`
  use arg listener
  .js~button~removeEventListener("keydown", listener)
  listener~release
  ::requires "JS.CLS"
`, keyboard);

// Both calls must reach the host before the first can return.
const waiting = new Map();
session.register("together", key => new Promise(resolve => {
  waiting.set(key, resolve);
  if (waiting.size === 2) {
    waiting.get("second")("two");
    waiting.get("first")("one");
  }
}));
const watchdog = setTimeout(() => session.cancelPending(), 10000);
try {
  const result = await session.runRexx(`
    job = .worker~new~start("work")
    first = together("first")
    return first job~result
    ::class worker
    ::method work
      return together("second")
  `);
  if (result !== "one two") throw new Error("wrong activity received a Promise result");
} finally {
  clearTimeout(watchdog);
}
const heading = document.createElement("h1");
heading.id = "sample";
document.body.append(heading);
const revoke = session.expose("document", document, {
  call: [{ name: "getElementById", result: { write: ["textContent"] } }],
});
await session.runRexx(`
  heading = .js~document~getElementById("sample")
  heading~textContent = "Hello"
  heading~release
  ::requires "/JS.CLS"
`);
if (heading.textContent !== "Hello") throw new Error("missing DOM write");
revoke();
heading.remove();
const rows = await session.toRexx([{ heading: "sample" }]);
await session.runRexx('use arg rows; rows[1]["heading"] = "edited"', rows);
if ((await rows.toJs({ deep: true }))[0].heading !== "edited") {
  throw new Error("missing record update");
}
rows.destroy();
await session.destroy();
