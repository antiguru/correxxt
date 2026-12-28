// The playground: runs any program, its own or one that a link brings.

import { linkTo, programIn } from "./address.js";
import { IrView } from "./ir.js";
import { Workbench, byId, make } from "./workbench.js";

const START = `/* Write a program, and press Run or Ctrl+Enter. */
parse version name level released
say "This is" name", language level" level"."
`;

const FROM_A_LINK = "This program came with a link. Read it before you run it.";
const BROKEN = "The link's program cannot be read, since its encoding is broken.";

const bench = new Workbench(byId("work"), keep);
bench.addButton("copy-link", "Copy link", copyLink, { aside: true });
const pane = make("div", "");
pane.id = "ir";
pane.hidden = true;
document.querySelector(".panes").append(pane);
const ir = new IrView(pane, bench);
const showIr = bench.addButton("show-ir", "IR", () => {
  ir.toggleOpen();
  showIr.setAttribute("aria-expanded", ir.open);
}, { aside: true });
showIr.title = "The ops that the program compiles to";
showIr.setAttribute("aria-controls", "ir");
showIr.setAttribute("aria-expanded", "false");

let addressing = null;

/** Keeps what is typed in the address, so that a reload or a bookmark brings it back. */
function keep(program) {
  byId("message").hidden = true;
  ir.edited();
  // A browser refuses an address that changes with every key.
  clearTimeout(addressing);
  addressing = setTimeout(() => {
    history.replaceState(null, "", linkTo(program, location.href));
  }, 500);
}

function say(message) {
  byId("message").textContent = message;
  byId("message").hidden = !message;
}

/** Opens the address's program. It waits for *Run*, so that a link starts nothing by itself. */
function open() {
  clearTimeout(addressing);
  let program = null;
  let message = "";
  try {
    program = programIn(location.hash);
    if (program) message = FROM_A_LINK;
  } catch {
    message = BROKEN;
  }
  bench.open(program ?? START, program ?? START);
  ir.edited();
  say(message);
}

async function copyLink() {
  const link = linkTo(bench.program, location.href);
  const button = byId("copy-link");
  try {
    await navigator.clipboard.writeText(link);
    button.textContent = "Copied";
    setTimeout(() => { button.textContent = "Copy link"; }, 2000);
  } catch {
    // Without the right to the clipboard, the reader copies it from here.
    const anchor = make("a", "", "Copy this link");
    anchor.href = link;
    bench.showResult(true, [anchor, " from its menu."]);
  }
}

await bench.load();
addEventListener("hashchange", open);
open();
bench.loadInterpreter().catch((error) => {
  byId("state").textContent = `The interpreter did not load: ${error.message}`;
});
