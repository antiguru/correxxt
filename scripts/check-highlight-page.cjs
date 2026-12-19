// Runs the book's `spec/assets/rexx-highlight.js` in Node against a page of three `rexx`
// blocks, with the module and glue laid out as the spec's deploy lays them out, and checks
// that the blocks are highlighted: the second is nested past the module's stack, and the
// third must still be highlighted after it.
// Usage: node scripts/check-highlight-page.cjs <dir with rexx-highlight.wasm and rexx-highlight-glue.js>
"use strict";
const fs = require("fs");
const path = require("path");

const dir = process.argv[2];
const depth = 40000;
const programs = ["say 1", "x = " + "(".repeat(depth) + "1" + ")".repeat(depth), "say 'é'"];
const blocks = programs.map((text) => ({
  textContent: text,
  innerHTML: null,
  classList: { names: [], add(name) { this.names.push(name); } },
}));

globalThis.path_to_root = "";
globalThis.window = { location: { href: "https://example.invalid/spec/page.html" } };
// A script the page runs after loading has no `currentScript`.
globalThis.document = { currentScript: null, querySelectorAll: () => blocks };
globalThis.fetch = (url) => {
  const file = path.join(dir, path.basename(new URL(url).pathname));
  const ok = fs.existsSync(file);
  return Promise.resolve({
    ok,
    text: () => Promise.resolve(fs.readFileSync(file, "utf8")),
    arrayBuffer: () => Promise.resolve(fs.readFileSync(file)),
  });
};
new Function(fs.readFileSync(path.join(__dirname, "../spec/assets/rexx-highlight.js"), "utf8"))();

const started = Date.now();
(function wait() {
  if (blocks[2].innerHTML === null && Date.now() - started < 30000) {
    setTimeout(wait, 50);
    return;
  }
  const want = [
    '<span class="hljs-keyword">say</span> <span class="hljs-number">1</span>',
    null,
    "<span class=\"hljs-keyword\">say</span> <span class=\"hljs-string\">'é'</span>",
  ];
  let failed = false;
  [0, 2].forEach((i) => {
    if (blocks[i].innerHTML !== want[i] || !blocks[i].classList.names.includes("hljs")) {
      console.error(`block ${i}: got ${JSON.stringify(blocks[i].innerHTML)}, want ${JSON.stringify(want[i])}`);
      failed = true;
    }
  });
  console.log(`the nested block was ${blocks[1].innerHTML === null ? "left as it is (the module trapped)" : "highlighted"}`);
  if (failed) {
    process.exit(1);
  }
  console.log("the page's blocks are highlighted");
})();
