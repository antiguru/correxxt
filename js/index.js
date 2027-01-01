import { completions, eventQueue } from "./promises.js";
import { encodeCollection, decodeCollection } from "./copies.js";
import { Wasi } from "./wasi.js";
import { objectTable, promiseOf } from "./objects.js";
import source from "./classes.js";

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const display = new TextDecoder();
const refs = new WeakMap();
const dispose = Symbol.dispose ?? Symbol.for("Symbol.dispose");

function decode(bytes) {
  try { return decoder.decode(bytes); }
  catch { return bytes; }
}

function bytes(value) {
  if (typeof value === "string") return encoder.encode(value);
  if (value instanceof Uint8Array) return value;
  throw new TypeError("expected a string or Uint8Array");
}

export class RexxError extends Error {
  constructor(message, condition, code) {
    super(message);
    this.name = "RexxError";
    this.condition = condition;
    this.major = code >>> 16;
    this.minor = code & 65535;
  }
}

async function loadModule(url) {
  if (url.protocol === "file:" && globalThis.process?.versions?.node) {
    const { readFile } = await import("node:fs/promises");
    return WebAssembly.compile(await readFile(url));
  }
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Cannot load ${url} (${response.status})`);
  return WebAssembly.compile(await response.arrayBuffer());
}

// A synchronous reactor may block only where the host permits Atomics.wait.
// The browser main thread (and pages without SharedArrayBuffer) still uses
// Wasi's immediate-return fallback.
function blockingSleep() {
  try {
    const word = new Int32Array(new SharedArrayBuffer(4));
    Atomics.wait(word, 0, 0, 0); // Probe permission without sleeping.
    return milliseconds => { Atomics.wait(word, 0, 0, milliseconds); };
  } catch {
    return undefined;
  }
}

/** Instantiate an independent interpreter. The compiled module can be shared. */
export async function loadCorrexxt({
  async: asynchronous = false, module, files, env, stdin = "", stdout = text => console.log(text),
  stderr = text => console.error(text), onEventError = error => stderr(String(error)), eventFields,
} = {}) {
  module ??= await loadModule(new URL("./correxxt_session.wasm", import.meta.url));
  let input = bytes(stdin);
  const streams = [null, stdout, stderr];
  // Only named functions registered with this session are reachable. A
  // callback never enters Wasm again while Rust holds the interpreter.
  const callbacks = new Map();
  let next = 1;
  let reply = null;
  const failed = Uint8Array.of(3);

  function encodeResult(value) {
    const [kind, , data] = argument(value);
    if (kind > 2) return failed;
    const result = new Uint8Array(1 + (data?.length ?? 0));
    result[0] = kind;
    if (data) result.set(data, 1);
    return result;
  }

  const queue = completions(failed);

  const device = {
    read() {
      const chunk = reply;
      reply = null;
      return chunk;
    },
    write(request) {
      reply = failed;
      try {
        const view = new DataView(request.buffer, request.byteOffset, request.length);
        const id = view.getUint32(0, true);
        if (id === 0) {
          if (!asynchronous || request.length !== 9) return;
          const value = view.getUint32(5, true);
          if (request[4] === 1) reply = queue.wait(value);
          if (request[4] === 2) queue.discard(value);
          return;
        }
        const callback = callbacks.get(id);
        if (!callback) return;
        const args = [];
        for (let i = 4; i < request.length;) {
          const tag = request[i++];
          if (tag === 0) args.push(undefined);
          else if (tag === 1) args.push(null);
          else if (tag === 2) {
            const size = view.getUint32(i, true);
            i += 4;
            if (i + size > request.length) return;
            args.push(decode(request.slice(i, i + size)));
            i += size;
          } else return;
        }
        const value = callback(...args);
        const promise = value instanceof Uint8Array ? null : promiseOf(value);
        if (promise) {
          // Observe rejections immediately, even for a synchronous caller.
          const pending = promise.then(result => {
            // JS object results carry a deferred permission check. Only
            // our private bridge can supply a function for the queue.
            if (callback === objects.invoke) return () => encodeResult(result());
            return encodeResult(result);
          }).catch(() => failed);
          if (asynchronous) reply = queue.start(pending);
        } else {
          reply = encodeResult(value);
        }
      } catch {
        // An exception must return to Rexx as a failed external routine.
      }
    },
  };
  const ids = new Map();
  function register(name, callback) {
    if (typeof name !== "string" || !/^[A-Za-z_.!?][A-Za-z0-9_.!?]*$/.test(name)) {
      throw new TypeError("expected a routine name");
    }
    if (typeof callback !== "function") throw new TypeError("expected a function");
    name = name.toUpperCase();
    const id = ids.get(name) ?? next++;
    if (id > 0xffffffff) throw new RangeError("too many registered routines");
    invoke(8, id, name);
    ids.set(name, id);
    callbacks.set(id, callback);
  }
  const block = asynchronous ? null : blockingSleep();
  const wasi = new Wasi({
    devices: { correxxt: device },
    args: ["correxxt"], env, files: { "/JS.CLS": source, ...files },
    sleep(ms) {
      if (!asynchronous) return block?.(ms);
      return new Promise(resolve => setTimeout(resolve, Math.min(ms, 0x7fffffff)));
    },
    readInput() {
      const chunk = input;
      input = null;
      return chunk?.length ? chunk : null;
    },
    write(number, chunk) { streams[number](display.decode(chunk)); },
  });
  const imports = wasi.calls();
  if (asynchronous) {
    if (typeof WebAssembly.Suspending !== "function" || typeof WebAssembly.promising !== "function") {
      throw new Error("WebAssembly JS Promise Integration is unavailable");
    }
    for (const name of ["fd_read", "poll_oneoff"]) {
      imports[name] = new WebAssembly.Suspending(imports[name]);
    }
  }
  const instance = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: imports });
  let wasm = instance.exports;
  wasi.memory = wasm.memory;
  wasm._initialize();
  let resume = asynchronous ? WebAssembly.promising(wasm.correxxt_invoke) : null;

  // Validate the whole call before touching the module's argument list. A
  // rejected argument must leave the next call's arguments unchanged.
  const owner = {};
  let busy = false;
  let loading = false;
  const occupied = () => busy || loading;
  const events = asynchronous ? eventQueue(occupied, async (id, args) => {
    const result = await dispatch(id, args);
    if (refs.has(result)) result.destroy();
  }, onEventError) : null;
  const objects = objectTable(decode, dispatch, events, eventFields);

  function argument(value) {
    if (value === undefined) return [0];
    if (value === null) return [1];
    const ref = refs.get(value);
    if (ref) return [3, check(ref)];
    if (typeof value === "boolean") value = value ? "1" : "0";
    if (typeof value === "bigint" || typeof value === "number") value = String(value);
    return [2, 0, bytes(value)];
  }

  function check(ref) {
    if (ref.owner !== owner) throw new TypeError("foreign Rexx object");
    if (!ref.id || !wasm) throw new Error("released Rexx object");
    return ref.id;
  }

  function stage(data) {
    const offset = wasm.correxxt_input(data.length) >>> 0;
    new Uint8Array(wasm.memory.buffer, offset, data.length).set(data);
  }

  function buffer(index) {
    const offset = wasm.correxxt_buffer(index) >>> 0;
    const size = wasm.correxxt_length(index) >>> 0;
    return new Uint8Array(wasm.memory.buffer, offset, size).slice();
  }

  // Finalization can run while a JS Promise has suspended the Wasm stack.
  // Drain those releases after copying all result buffers.
  const deferred = [];
  const finalizers = new FinalizationRegistry(id => {
    if (!wasm) return;
    if (busy) deferred.push(id);
    else invoke(6, id);
  });

  function start(data, args) {
    if (!wasm) throw new Error("closed Rexx session");
    if (occupied()) throw new Error("recursive entry into a Rexx session");
    const values = args.map(argument);
    const payload = bytes(data);
    for (const [kind, handle, text] of values) {
      if (text) stage(text);
      if (!wasm.correxxt_arg(kind, handle)) throw new Error("invalid Rexx argument");
    }
    stage(payload);
    busy = true;
  }

  function answer(kind, op) {
    const detail = wasm.correxxt_detail() >>> 0;
    const result = kind === 3 || kind === 4 ? proxy(detail, kind === 4) : undefined;
    for (const number of [1, 2]) {
      const chunk = buffer(number);
      if (chunk.length) streams[number](display.decode(chunk));
    }
    switch (kind) {
      case 0: return undefined;
      case 1: return null;
      case 2: return op === 10 ? decodeCollection(buffer(0), decode) : decode(buffer(0));
      case 3: case 4: return result;
      case 5: throw new RexxError(display.decode(buffer(0)), display.decode(buffer(3)), detail);
      default: throw new Error("unexpected Rexx result");
    }
  }

  function finish() {
    objects.endEvent();
    busy = false;
    reply = null;
    while (deferred.length) wasm.correxxt_invoke(6, deferred.pop());
    events?.resume();
  }

  function invoke(op, id = 0, data = "", args = []) {
    start(data, args);
    try {
      return answer(wasm.correxxt_invoke(op, id), op);
    } finally {
      finish();
    }
  }

  async function invokeAsync(op, id = 0, data = "", args = []) {
    start(data, args);
    try {
      return answer(await resume(op, id), op);
    } finally {
      finish();
    }
  }

  // A suspending import needs a promising entry even when this particular
  // read has an immediate answer. Only handle removal and registration
  // cannot run guest code or read from a device.
  const enter = asynchronous ? invokeAsync : invoke;

  function proxy(id, callable) {
    const ref = { id, owner };
    const send = (name, ...args) => enter(4, check(ref), name, args);
    function toJs({ deep = false } = {}) {
      if (deep) return enter(10, check(ref));
      const dimension = send("DIMENSION");
      // ARRAY~new has no dimension until its first assignment.
      if (dimension === "0") return [];
      if (dimension !== "1") throw new TypeError("expected a one-dimensional Array");
      const result = new Array(Number(send("SIZE")));
      for (let i = 1; i <= result.length; i++) {
        if (send("HASINDEX", i) === "1") result[i - 1] = send("AT", i);
      }
      return result;
    }
    async function toJsAsync({ deep = false } = {}) {
      if (deep) return enter(10, check(ref));
      const dimension = await send("DIMENSION");
      if (dimension === "0") return [];
      if (dimension !== "1") throw new TypeError("expected a one-dimensional Array");
      const result = new Array(Number(await send("SIZE")));
      for (let i = 1; i <= result.length; i++) {
        if (await send("HASINDEX", i) === "1") result[i - 1] = await send("AT", i);
      }
      return result;
    }
    function destroy() {
      if (ref.id && wasm) {
        if (busy) deferred.push(ref.id);
        else invoke(6, ref.id);
      }
      ref.id = 0;
      finalizers.unregister(ref);
    }
    const target = callable ? (...args) => enter(3, check(ref), "", args) : Object.create(null);
    const object = new Proxy(target, {
      get(target, key, receiver) {
        if (key === "send") return send;
        if (key === "toJs") return asynchronous ? toJsAsync : toJs;
        if (key === "destroy" || key === dispose) return destroy;
        // Promise resolution must never send THEN to a Rexx object.
        if (key === "then") return undefined;
        if (typeof key !== "string" || key in target) return Reflect.get(target, key, receiver);
        return (...args) => send(key, ...args);
      },
      set() { throw new TypeError("use send() for Rexx setters"); },
    });
    refs.set(object, ref);
    finalizers.register(object, id, ref);
    return object;
  }

  function cleanup() {
    callbacks.clear();
    objects.clear();
    resume = null;
    wasm = null;
    wasi.memory = null;
  }
  function destroy() {
    if (!wasm) return;
    if (occupied()) throw new Error("recursive entry into a Rexx session");
    events?.close();
    if (asynchronous) return enter(7).finally(cleanup);
    try { enter(7); } finally { cleanup(); }
  }
  await enter(0);
  let deliver;
  function dispatch(id, args) {
    if (occupied()) throw new Error("recursive entry into a Rexx session");
    if (deliver) return deliver.send("DISPATCH", id, ...objects.argumentsFor(args));
    const load = enter(1, 0, 'return .JS\n::requires "/JS.CLS"');
    if (asynchronous) {
      // Keep the session reserved across the gap between the first
      // callback's class lookup and its message send.
      loading = true;
      return load.then(cls => {
        loading = false;
        deliver = cls;
        return deliver.send("DISPATCH", id, ...objects.argumentsFor(args));
      }, error => {
        loading = false;
        events.resume();
        throw error;
      });
    }
    deliver = load;
    return deliver.send("DISPATCH", id, ...objects.argumentsFor(args));
  }
  register("jsBind", objects.bind);
  register("jsUnbind", objects.unbind);
  register("jsReference", objects.reference);
  register("jsMembers", objects.describe);
  register("jsInvoke", objects.invoke);
  register("jsRelease", objects.release);
  const reserved = new Set(["JSBIND", "JSUNBIND", "JSREFERENCE", "JSMEMBERS", "JSINVOKE", "JSRELEASE"]);
  function registerPublic(name, callback) {
    if (typeof name === "string" && reserved.has(name.toUpperCase())) {
      throw new TypeError("reserved JS bridge routine");
    }
    return register(name, callback);
  }
  const toRexx = value => enter(9, 0, encodeCollection(value, refs));
  return {
    toRexx: asynchronous ? async value => toRexx(value) : toRexx,
    register: registerPublic, cancelPending: queue.cancelPending,
    expose(name, target, members) {
      if (!wasm) throw new Error("closed Rexx session");
      return objects.expose(name, target, members);
    },
    runRexx: (source, ...args) => enter(1, 0, source, args),
    newRoutine: (name, source) => enter(2, 0, name, [bytes(source)]),
    callProgram: (path, ...args) => enter(5, 0, path, args),
    destroy,
    [asynchronous ? Symbol.asyncDispose ?? Symbol.for("Symbol.asyncDispose") : dispose]: destroy,
  };
}
