// Runs in the browser alongside the built package. Test a real DOM receiver,
// a listener kept after the initial call, and a Promise inside its method.
import { loadCorrexxt } from "./index.js";

const button = document.createElement("button");
const session = await loadCorrexxt({ async: true });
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
await session.destroy();
