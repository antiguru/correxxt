import { Wasi } from "./wasi.js";
import { objectTable } from "./objects.js";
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
  module, files, env, stdin = "", stdout = text => console.log(text),
  stderr = text => console.error(text),
} = {}) {
  module ??= await loadModule(new URL("./correxxt_session.wasm", import.meta.url));
  let input = bytes(stdin);
  const streams = [null, stdout, stderr];
  // Only named functions registered with this session are reachable. A
  // callback never enters Wasm again while Rust holds the interpreter.
  const callbacks = new Map();
  let next = 1;
  let reply = null;
  const device = {
    read() {
      const chunk = reply;
      reply = null;
      return chunk;
    },
    write(request) {
      reply = Uint8Array.of(3);
      try {
        const view = new DataView(request.buffer, request.byteOffset, request.length);
        const callback = callbacks.get(view.getUint32(0, true));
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
        const [kind, , data] = argument(callback(...args));
        if (kind > 2) return;
        reply = new Uint8Array(1 + (data?.length ?? 0));
        reply[0] = kind;
        if (data) reply.set(data, 1);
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
  const wasi = new Wasi({
    devices: { correxxt: device },
    args: ["correxxt"], env, files: { "/JS.CLS": source, ...files },
    sleep: blockingSleep(),
    readInput() {
      const chunk = input;
      input = null;
      return chunk?.length ? chunk : null;
    },
    write(number, chunk) { streams[number](display.decode(chunk)); },
  });
  const instance = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi.calls() });
  let wasm = instance.exports;
  wasi.memory = wasm.memory;
  wasm._initialize();

  // Validate the whole call before touching the module's argument list. A
  // rejected argument must leave the next call's arguments unchanged.
  const owner = {};
  let busy = false;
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

  function invoke(op, id = 0, data = "", args = []) {
    if (!wasm) throw new Error("closed Rexx session");
    if (busy) throw new Error("recursive entry into a Rexx session");
    const values = args.map(argument);
    const payload = bytes(data);
    busy = true;
    try {
      for (const [kind, handle, text] of values) {
        if (text) stage(text);
        if (!wasm.correxxt_arg(kind, handle)) throw new Error("invalid Rexx argument");
      }
      stage(payload);
      const kind = wasm.correxxt_invoke(op, id);
      const detail = wasm.correxxt_detail() >>> 0;
      const result = kind === 3 || kind === 4 ? proxy(detail, kind === 4) : undefined;
      for (const number of [1, 2]) {
        const chunk = buffer(number);
        if (chunk.length) streams[number](display.decode(chunk));
      }
      switch (kind) {
        case 0: return undefined;
        case 1: return null;
        case 2: return decode(buffer(0));
        case 3: case 4: return result;
        case 5: throw new RexxError(display.decode(buffer(0)), display.decode(buffer(3)), detail);
        default: throw new Error("unexpected Rexx result");
      }
    } finally {
      busy = false;
    }
  }

  const finalizers = new FinalizationRegistry(id => {
    if (wasm) invoke(6, id);
  });

  function proxy(id, callable) {
    const ref = { id, owner };
    const send = (name, ...args) => invoke(4, check(ref), name, args);
    function toJs() {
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
    function destroy() {
      if (ref.id && wasm) invoke(6, ref.id);
      ref.id = 0;
      finalizers.unregister(ref);
    }
    const target = callable ? (...args) => invoke(3, check(ref), "", args) : Object.create(null);
    const object = new Proxy(target, {
      get(target, key, receiver) {
        if (key === "send") return send;
        if (key === "toJs") return toJs;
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

  function destroy() {
    if (!wasm) return;
    if (busy) throw new Error("recursive entry into a Rexx session");
    try { invoke(7); } finally {
      callbacks.clear();
      objects.clear();
      wasm = null;
      wasi.memory = null;
    }
  }
  invoke(0);
  let deliver;
  const objects = objectTable(decode, (id, args) => {
    deliver ??= invoke(1, 0, 'return .JS\n::requires "/JS.CLS"');
    return deliver.send("DISPATCH", id, ...args);
  });
  register("jsBind", objects.bind);
  register("jsUnbind", objects.unbind);
  register("jsReference", objects.reference);
  register("jsInvoke", objects.invoke);
  const reserved = new Set(["JSBIND", "JSUNBIND", "JSREFERENCE", "JSINVOKE"]);
  function registerPublic(name, callback) {
    if (typeof name === "string" && reserved.has(name.toUpperCase())) {
      throw new TypeError("reserved JS bridge routine");
    }
    return register(name, callback);
  }
  return {
    register: registerPublic,
    expose(name, target, members) {
      if (!wasm) throw new Error("closed Rexx session");
      return objects.expose(name, target, members);
    },
    runRexx: (source, ...args) => invoke(1, 0, source, args),
    newRoutine: (name, source) => invoke(2, 0, name, [bytes(source)]),
    callProgram: (path, ...args) => invoke(5, 0, path, args),
    destroy, [dispose]: destroy,
  };
}
