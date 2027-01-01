// Package JS.CLS verbatim so a session created with a precompiled module
// needs no additional fetch, even in a browser worker.
import { readFileSync } from "node:fs";
const source = readFileSync(new URL("./JS.CLS", import.meta.url), "utf8");
console.log("export default " + JSON.stringify(source) + ";");
