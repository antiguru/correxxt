// Runs one program in correxxt.wasm, away from the page, so that a program that never ends can be
// stopped by ending the worker. The page sends one `run` message and then the input it is asked for,
// and a command for each stop of a program that is stepped.

import { Wasi } from "./wasi.js";

/** How much a program may write before its run is ended. */
const MOST_OUTPUT = 2_000_000;
/** How many writes are sent as they come. Later ones are sent together, each `OUTPUT_WAIT`
 * milliseconds: a program that writes without end would drown the page in messages. */
const SENT_AT_ONCE = 5000;
const OUTPUT_WAIT = 30;

/** What ends a run that writes too much. */
class TooMuchOutput extends Error {}

let answerInput = null;
/** Commands for the stepper that it has not asked for, or what takes the one that it waits for. */
let commands = [];
let takeCommand = null;

onmessage = ({ data }) => {
  if (data.type === "run") {
    run(data).catch((error) => postMessage({ type: "failed", message: String(error) }));
  } else if (data.type === "input") {
    answerInput?.(data.text === null ? null : new TextEncoder().encode(data.text));
    answerInput = null;
  } else if (data.type === "step") {
    const command = new TextEncoder().encode(`${data.command}\n`);
    if (takeCommand) takeCommand(command);
    else commands.push(command);
    takeCommand = null;
  }
};

/** `pieces` with each run of one stream's writes in one piece. */
function joined(pieces) {
  const runs = [];
  for (const piece of pieces) {
    if (runs.at(-1)?.[0].number === piece.number) runs.at(-1).push(piece);
    else runs.push([piece]);
  }
  return runs.map((writes) => {
    const bytes = new Uint8Array(writes.reduce((length, write) => length + write.bytes.length, 0));
    let at = 0;
    for (const write of writes) {
      bytes.set(write.bytes, at);
      at += write.bytes.length;
    }
    return { number: writes[0].number, bytes };
  });
}

async function run({ module, args, env, files, input, stepped, mostOutput = MOST_OUTPUT }) {
  let pending = [];
  let sent = performance.now();
  let written = 0;
  let writes = 0;
  const flush = () => {
    if (pending.length > 0) postMessage({ type: "output", pieces: joined(pending) });
    pending = [];
    sent = performance.now();
  };
  const queued = input === undefined ? null : [new TextEncoder().encode(input)];
  const step = {
    write(bytes) {
      flush();
      postMessage({ type: "stopped", stop: JSON.parse(new TextDecoder().decode(bytes)) });
    },
    read() {
      if (commands.length > 0) return commands.shift();
      return new Promise((resolve) => { takeCommand = resolve; });
    },
  };
  const wasi = new Wasi({
    args,
    env,
    files,
    devices: stepped ? { step } : {},
    write(number, bytes) {
      written += bytes.length;
      pending.push({ number, bytes });
      if (written > mostOutput) throw new TooMuchOutput();
      writes += 1;
      if (writes <= SENT_AT_ONCE || performance.now() - sent > OUTPUT_WAIT) flush();
    },
    readInput() {
      if (queued) return queued.shift() ?? null;
      flush();
      postMessage({ type: "wants-input" });
      return new Promise((resolve) => { answerInput = resolve; });
    },
    sleep(milliseconds) {
      flush();
      if (Wasi.canSuspend()) return new Promise((resolve) => setTimeout(resolve, milliseconds));
      for (const end = performance.now() + milliseconds; performance.now() < end;);
    },
  });
  try {
    await wasi.run(module);
    flush();
    postMessage({ type: "ended" });
  } catch (error) {
    flush();
    if (!(error instanceof TooMuchOutput)) throw error;
    postMessage({ type: "too-much-output" });
  }
}
