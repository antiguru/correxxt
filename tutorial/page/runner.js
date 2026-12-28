// Runs programs for the page, each in a worker of its own.

import { PROGRAM, invocation } from "./engine.js";
import { Wasi } from "./wasi.js";

/** How long a listing of the IR may be, in bytes. A page with a longer one would hardly move. */
const MOST_LISTING = 20_000_000;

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
   *
   * With `stopped`, the program is stepped: `step(command)` takes the first command and then one
   * for each `stopped(stop)` (`docs/design/architecture.md`, "The IR view").
   */
  start(program, { write, ask, input, limit, stopped }) {
    const command = invocation(program);
    if (stopped) command.env.REXX_STEP = "/dev/step";
    return this.launch({ ...command, stepped: stopped !== undefined }, {
      write, ask, input, limit, stopped,
    });
  }

  /** The IR of `program` as an object: its `bodies`, or an `error`, or `null` where the listing
   * would be too long. */
  async listing(program) {
    let text = "";
    const { files } = invocation(program);
    const command = {
      args: ["rexx-ir", PROGRAM], env: {}, files, mostOutput: MOST_LISTING,
    };
    const run = this.launch(command, { write: (_, piece) => { text += piece; }, limit: 20000 });
    const ended = await run.ended;
    if (ended === "too much output") return null;
    if (ended !== "end") throw new Error(`the listing did not end: ${ended}`);
    return JSON.parse(text);
  }

  /** Starts the interpreter as `command` says. The rest is as `start` has it. */
  launch(command, { write, ask, input, limit, stopped }) {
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
        else if (data.type === "stopped") stopped(data.stop);
        else if (data.type === "too-much-output") finish("too much output");
        else if (data.type === "ended") finish("end");
        else fail(data.message);
      };
      this.load().then(
        (module) => worker.postMessage({ type: "run", module, input, ...command }),
        (error) => fail(error.message),
      );
    });
    return {
      ended,
      stop: () => finish("stopped"),
      answer: (text) => worker.postMessage({ type: "input", text }),
      step: (command) => worker.postMessage({ type: "step", command }),
    };
  }

  /** Whether a program can wait here for input that is typed while it runs. */
  static canAsk() {
    return Wasi.canSuspend();
  }
}
