// Assimilate native, foreign-realm and custom thenables. Read then exactly
// once (it may be a getter), and call it with its original receiver.
export function promiseOf(value) {
  if (value === null || (typeof value !== "object" && typeof value !== "function")) return null;
  const then = value.then;
  if (typeof then !== "function") return null;
  return Promise.resolve({ then(resolve, reject) { Reflect.apply(then, value, [resolve, reject]); } });
}

const forbidden = new Set(["__proto__", "prototype", "constructor"]);

function members(names = [], ancestors) {
  if (!Array.isArray(names)) throw new TypeError("expected a list of member names");
  const allowed = new Map();
  for (const rule of names) {
    const simple = typeof rule === "string";
    const name = simple ? rule : rule?.name;
    if (typeof name !== "string" || !name || forbidden.has(name) || (!simple && !ancestors)) {
      throw new TypeError("invalid exposed member");
    }
    if (allowed.has(name)) throw new TypeError("duplicate exposed member");
    allowed.set(name, simple ? null : permissions(rule.result, ancestors));
  }
  return allowed;
}

// Snapshot each path separately, even when the host reuses a declaration.
function permissions(spec, ancestors = new Set()) {
  if (!spec || typeof spec !== "object" || Array.isArray(spec) || ancestors.has(spec)) {
    throw new TypeError("invalid JS result permissions");
  }
  ancestors.add(spec);
  const result = { get: members(spec.read, ancestors), set: members(spec.write), call: members(spec.call, ancestors) };
  ancestors.delete(spec);
  return result;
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
    for (const name of fields.keys()) {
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

  function insert(target, allowed, siblings) {
    if (siblings !== byObject && byId.size - byName.size >= 4096) {
      throw new RangeError("too many retained JS results");
    }
    if (!Number.isSafeInteger(next)) throw new RangeError("JS handle space exhausted");
    const id = String(next++);
    byId.set(id, { target, ...allowed, siblings, children: new Map() });
    siblings.set(target, id);
    return id;
  }

  // A child's siblings are the results of one member on one parent.
  // Never consult another path's permissions, even for a named target.
  function derived(parent, allowed, target) {
    const { children } = entry(parent);
    if (!children.has(allowed)) children.set(allowed, new Map());
    const siblings = children.get(allowed);
    return siblings.get(target) ?? insert(target, allowed, siblings);
  }

  function remove(id) {
    const item = byId.get(id);
    if (!item) return;
    for (const siblings of item.children.values()) {
      for (const child of siblings.values()) remove(child);
    }
    item.siblings.delete(item.target);
    byId.delete(id);
  }

  function release(id) {
    if (!byId.has(id)) return;
    const item = entry(id);
    if (item.siblings === byObject) throw new TypeError("only the host may revoke a named object");
    remove(id);
  }

  function expose(name, target, spec = {}) {
    if (typeof name !== "string" || !name || typeof target !== "object" || target === null) {
      throw new TypeError("expected a name and an object");
    }
    const allowed = permissions(spec);
    if (byName.has(name) || byObject.has(target)) throw new Error("already exposed");
    const id = insert(target, allowed, byObject);
    byName.set(name, id);
    return () => {
      if (byName.get(name) !== id) return;
      byName.delete(name);
      remove(id);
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
      for (const op of ["get", "set", "call"]) include(op, item[op].keys());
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

  function pack(value, parent, allowed, settled = false) {
    // Only a new derived grant needs a still-live parent. Copyable
    // values and independently exposed objects do not grant new access.
    if (value == null) return null;
    if (byObject.has(value)) {
      return "O" + (allowed ? derived(parent, allowed, value) : byObject.get(value));
    }
    if (typeof value === "boolean") return value ? "S1" : "S0";
    if (["string", "number", "bigint"].includes(typeof value)) return "S" + value;
    if (value instanceof Uint8Array) {
      const result = new Uint8Array(value.length + 1);
      result[0] = 83; // S
      result.set(value, 1);
      return result;
    }
    // Allocate a handle only on delivery. A discarded, cancelled or
    // synchronous call may never consume the result of this Promise.
    const pending = !settled && promiseOf(value);
    if (pending) return pending.then(result => () => pack(result, parent, allowed, true));
    if (allowed && typeof value === "object") return "O" + derived(parent, allowed, value);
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
    const allowed = item[op].get(name);
    if (op === "call") return pack(Reflect.apply(Reflect.get(target, name), target, args), id, allowed);
    if (op === "get" && !args.length) return pack(Reflect.get(target, name), id, allowed);
    if (op === "set" && args.length === 1 && Reflect.set(target, name, args[0])) return null;
    throw new TypeError("invalid JS operation");
  }

  function clear() {
    for (const id of listeners.keys()) unbind(id);
    byName.clear();
    byObject.clear();
    byId.clear();
  }
  return { argumentsFor, endEvent, expose, describe, reference, invoke, release, bind, unbind, clear };
}
