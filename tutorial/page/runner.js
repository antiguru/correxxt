// Runs programs for the page, each in a worker of its own.

import { invocation } from "./engine.js";
import { Wasi } from "./wasi.js";

export class Runner {
  constructor() {
    this.module = null;
    this.spare = null;
  }

  /** Fetches and compiles the interpreter, once. */
  load() {
    this.module ??= this.compile();
    return this.module;
  }

  async compile() {
    const url = new URL("correxxt.wasm", import.meta.url);
    try {
      return await WebAssembly.compileStreaming(fetch(url));
    } catch {
      // A server that names no type for the file, or a browser that compiles no stream.
      const response = await fetch(url);
      if (!response.ok) throw new Error(`correxxt.wasm: ${response.status}`);
      return WebAssembly.compile(await response.arrayBuffer());
    }
  }

  worker() {
    return new Worker(new URL("worker.js", import.meta.url), { type: "module" });
  }

  /**
   * Starts `program` and answers the run: `ended` is a promise of how it ended, `stop()` ends it,
   * and `answer(text)` gives the input it waits for, or `null` for the end of the input.
   *
   * `write(number, text)` takes output (1) and error output (2), and `ask()` says that the program
   * waits for input. With `input`, the program reads that instead and `ask` is not called. `ended`
   * is `"end"`, `"stopped"`, `"late"` for a run longer than `limit` milliseconds, or `"too much
   * output"`, and fails where the interpreter did not run.
   */
  start(program, { write, ask, input, limit }) {
    const worker = this.spare ?? this.worker();
    // The next run then has a worker that has loaded its scripts.
    this.spare = this.worker();
    const texts = [1, 2].map(() => new TextDecoder());
    let finish;
    const ended = new Promise((resolve, reject) => {
      const timer = limit && setTimeout(() => finish("late"), limit);
      const close = () => {
        clearTimeout(timer);
        worker.terminate();
      };
      finish = (how) => {
        close();
        resolve(how);
      };
      const fail = (message) => {
        close();
        reject(new Error(message));
      };
      worker.onerror = (event) => fail(event.message || "the worker did not start");
      worker.onmessage = ({ data }) => {
        if (data.type === "output") {
          for (const { number, bytes } of data.pieces) {
            write(number, texts[number - 1].decode(bytes, { stream: true }));
          }
        } else if (data.type === "wants-input") ask();
        else if (data.type === "too-much-output") finish("too much output");
        else if (data.type === "ended") finish("end");
        else fail(data.message);
      };
      this.load().then(
        (module) => worker.postMessage({ type: "run", module, input, ...invocation(program) }),
        (error) => fail(error.message),
      );
    });
    return {
      ended,
      stop: () => finish("stopped"),
      answer: (text) => worker.postMessage({ type: "input", text }),
    };
  }

  /** Whether a program can wait here for input that is typed while it runs. */
  static canAsk() {
    return Wasi.canSuspend();
  }
}
