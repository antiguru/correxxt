// Assimilate native, foreign-realm and custom thenables. Read then exactly
// once (it may be a getter), and call it with its original receiver.
export function promiseOf(value) {
  if (value === null || (typeof value !== "object" && typeof value !== "function")) return null;
  const then = value.then;
  if (typeof then !== "function") return null;
  return Promise.resolve({ then(resolve, reject) { Reflect.apply(then, value, [resolve, reject]); } });
}

const forbidden = new Set(["__proto__", "prototype", "constructor"]);

function members(names = []) {
  if (!Array.isArray(names)) throw new TypeError("expected a list of member names");
  for (const name of names) {
    if (typeof name !== "string" || !name || forbidden.has(name)) {
      throw new TypeError("invalid exposed member");
    }
  }
  return new Set(names);
}

// External event sources can keep a listener after removal. Disconnect
// the function from the session on release, even if the source retains it.
function listener(send, count) {
  const call = (...args) => {
    if (!send) throw new Error("released Rexx callback");
    return send(count === null ? args : args.slice(0, count));
  };
  return { call, release() { send = null; } };
}

// A handle is an index, not authority. Even a direct device request can
// reach only objects and operations the host exposed to this session.
export function objectTable(decode, dispatch, events, eventFields) {
  const byName = new Map();
  const byId = new Map();
  const byObject = new Map();
  let next = 1;
  const listeners = new Map();

  const fields = members(eventFields);
  let active;

  function scalar(value) {
    if (value === null || value === undefined || ["string", "number", "bigint", "boolean"].includes(typeof value)) {
      return value;
    }
    throw new TypeError("expected a scalar event argument");
  }

  function snapshot(event) {
    const values = new Map();
    for (const name of fields) {
      const value = scalar(Reflect.get(event, name));
      if (value == null) values.set(name, null);
      else if (typeof value === "boolean") values.set(name, value ? "S1" : "S0");
      else values.set(name, "S" + value);
    }
    return values;
  }

  // Waiting events carry values only. Issue a handle when the handler
  // enters Wasm. It never enters byId, so unpack cannot pass it to a host.
  function argumentsFor(args) {
    if (Array.isArray(args)) return args;
    active = { id: "E" + next++, values: args };
    return [active.id];
  }

  function endEvent() {
    active = undefined;
  }

  function bind(count, queued = "0", event = "0") {
    if (count !== null && (typeof count !== "string" || !/^\d+$/.test(count))) {
      throw new TypeError("expected a callback argument count");
    }
    if (queued !== "0" && queued !== "1") throw new TypeError("expected a queue flag");
    if (queued === "1" && !events) throw new TypeError("queued callbacks require async");
    const id = String(next++);
    listeners.set(id, listener(args => {
      if (event === "1") args = snapshot(args[0]);
      else if (queued === "1") {
        args = args.map(value => value instanceof Uint8Array ? new Uint8Array(value) : scalar(value));
      }
      return queued === "1" ? events.submit(id, args) : dispatch(id, args);
    }, count));
    return id;
  }

  function unbind(id) {
    listeners.get(id)?.release();
    listeners.delete(id);
    events?.discard(id);
  }

  function expose(name, target, { read, write, call } = {}) {
    if (typeof name !== "string" || !name || typeof target !== "object" || target === null) {
      throw new TypeError("expected a name and an object");
    }
    if (byName.has(name) || byObject.has(target)) throw new Error("already exposed");
    const id = String(next++);
    byId.set(id, {
      target, get: members(read), set: members(write), call: members(call),
    });
    byName.set(name, id);
    byObject.set(target, id);
    return () => {
      if (!byId.delete(id)) return;
      byName.delete(name);
      byObject.delete(target);
    };
  }

  // JS.CLS resolves Rexx messages. Other names still work through the
  // explicit exact-name calls. Never enumerate the target or run a getter.
  function describe(id) {
    const pairs = [];
    function include(op, names) {
      for (const name of names) {
        if (/^[A-Za-z_$!?][A-Za-z0-9_$!?]*$/.test(name)) pairs.push(op, name);
      }
    }
    if (id === undefined) include("object", byName.keys());
    else if (active && active.id === id) include("get", active.values.keys());
    else {
      const item = entry(id);
      for (const op of ["get", "set", "call"]) include(op, item[op]);
    }
    return pairs.join(" ");
  }

  function reference(name) {
    const id = byName.get(name);
    if (!id) throw new Error("unknown JS object");
    return id;
  }

  function entry(id) {
    const item = byId.get(id);
    if (!item) throw new Error("released JS object");
    return item;
  }

  function unpack(arg) {
    if (arg === "N") return null;
    if (arg === "U") return undefined;
    if (arg.startsWith("O")) return entry(arg.slice(1)).target;
    if (arg.startsWith("C")) return listeners.get(arg.slice(1)).call;
    if (!/^S(?:[0-9A-F]{2})*$/.test(arg)) throw new TypeError("invalid JS argument");
    const bytes = new Uint8Array((arg.length - 1) / 2);
    for (let i = 0; i < bytes.length; i++) {
      bytes[i] = parseInt(arg.slice(1 + 2 * i, 3 + 2 * i), 16);
    }
    return decode(bytes);
  }

  function pack(value) {
    if (value == null) return null;
    if (byObject.has(value)) return "O" + byObject.get(value);
    if (typeof value === "boolean") return value ? "S1" : "S0";
    if (["string", "number", "bigint"].includes(typeof value)) return "S" + value;
    if (value instanceof Uint8Array) {
      const result = new Uint8Array(value.length + 1);
      result[0] = 83; // S
      result.set(value, 1);
      return result;
    }
    const pending = promiseOf(value);
    if (pending) return pending.then(pack);
    throw new TypeError("unexposed JS result");
  }

  function invoke(id, op, name, list) {
    if (active && active.id === id) {
      if (op !== "get" || list !== "" || !active.values.has(name)) {
        throw new TypeError("event field not exposed");
      }
      return active.values.get(name);
    }
    const item = entry(id);
    if (!["get", "set", "call"].includes(op) || !item[op].has(name)) {
      throw new TypeError("member not exposed");
    }
    const args = list === "" ? [] : list.split(",").map(unpack);
    const { target } = item;
    if (op === "call") return pack(Reflect.apply(Reflect.get(target, name), target, args));
    if (op === "get" && !args.length) return pack(Reflect.get(target, name));
    if (op === "set" && args.length === 1 && Reflect.set(target, name, args[0])) return null;
    throw new TypeError("invalid JS operation");
  }

  function clear() {
    for (const id of listeners.keys()) unbind(id);
    byName.clear();
    byObject.clear();
    byId.clear();
  }
  return { argumentsFor, endEvent, expose, describe, reference, invoke, bind, unbind, clear };
}
