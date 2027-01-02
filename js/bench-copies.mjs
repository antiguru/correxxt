// Compare the same 100 rows and two columns on both paths. Time the read
// only, with the session and its Rexx objects already created.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const { loadCorrexxt } = await import(pathToFileURL(resolve(process.argv[2], "index.js")));
const session = await loadCorrexxt();
try {
  const rows = session.toRexx(Array.from({ length: 100 }, (_, id) => ({
    id, name: "Row " + id,
  })));
  function sends() {
    return rows.toJs().map(row => {
      try {
        return Object.assign(Object.create(null), { id: row.at("id"), name: row.at("name") });
      } finally {
        row.destroy();
      }
    });
  }
  function bulk() { return rows.toJs({ deep: true }); }
  assert.deepEqual(sends(), bulk());
  for (const read of [sends, bulk]) {
    const samples = [];
    for (let i = 0; i < 11; i++) {
      const start = performance.now();
      read();
      samples.push(performance.now() - start);
    }
    const median = samples.sort((a, b) => a - b)[5];
    console.log(read.name, median.toFixed(3), "ms median per 100 records");
  }
  rows.destroy();
} finally {
  session.destroy();
}
