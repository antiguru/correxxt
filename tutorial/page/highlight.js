// Colours Rexx as correxxt reads it, with the highlighter of the specification's examples
// (`src/highlight`). Where its two files are absent, a program stays in one colour.

/** The classes of `src/highlight/src/lib.rs`'s `Class`, in its numbering. */
const CLASSES = ["keyword", "variable", "constant", "environment", "string", "operator", "comment",
  "label", "directive"];

let bindgen = null;

/** Loads the highlighter, whose script `index.html` names. Answers whether there is one. */
export async function load() {
  if (typeof wasm_bindgen === "undefined") return false;
  try {
    await wasm_bindgen({ module_or_path: new URL("rexx-highlight.wasm", import.meta.url) });
    bindgen = wasm_bindgen;
    return true;
  } catch {
    return false;
  }
}

/** The pieces of `program` in order, each `{ text, name }` with a class or none. */
export function highlight(program) {
  if (!bindgen) return [{ text: program, name: "" }];
  const bytes = new TextEncoder().encode(program);
  const decoder = new TextDecoder();
  const spans = bindgen.rexx_highlight(bytes);
  const pieces = [];
  let last = 0;
  const add = (end, name) => {
    if (end > last) pieces.push({ text: decoder.decode(bytes.subarray(last, end)), name });
    last = Math.max(last, end);
  };
  for (let at = 0; at < spans.length; at += 3) {
    add(spans[at], "");
    add(spans[at + 1], CLASSES[spans[at + 2]]);
  }
  add(bytes.length, "");
  return pieces;
}
