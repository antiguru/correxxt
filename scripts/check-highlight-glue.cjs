// Loads the wasm highlighter as a page does, through the classic-script glue that
// `wasm-bindgen --target no-modules` writes, and checks the spans of two programs.
// Usage: node scripts/check-highlight-glue.cjs <dir with correxxt_highlight.js and _bg.wasm>
"use strict";
const fs = require("fs");
const path = require("path");

const dir = process.argv[2];
const glue = fs.readFileSync(path.join(dir, "correxxt_highlight.js"), "utf8");
const bindgen = new Function(glue + "\nreturn wasm_bindgen;")();
bindgen.initSync({ module: fs.readFileSync(path.join(dir, "correxxt_highlight_bg.wasm")) });

function check(text, want) {
  const got = Array.from(bindgen.rexx_highlight(new TextEncoder().encode(text)));
  if (JSON.stringify(got) !== JSON.stringify(want)) {
    console.error(`${JSON.stringify(text)}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
    process.exit(1);
  }
}

// SAY is a keyword (0), 1 a constant (2).
check("say 1", [0, 3, 0, 4, 5, 2]);
// Offsets are UTF-8 bytes: the string 'é' is four bytes, and the comment after it starts at 9.
check("say 'é' /* c */", [0, 3, 0, 4, 8, 4, 9, 16, 6]);
console.log("the glue and module answer the spans");
