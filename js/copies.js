// The other end of this format is src/correxxt/src/session/copy.rs.
// Keep lengths independent of string decoding so arbitrary bytes survive.
const HOLE = 0, NIL = 1, TEXT = 2, ARRAY = 3, RECORD = 4;
const MAX_BYTES = 4 * 1024 * 1024;
const encoder = new TextEncoder();

export function encodeCollection(root, refs) {
  const path = new Set();
  let slots = 16384;
  let bytes = new Uint8Array(256);
  let at = 0;

  function reserve(count) {
    if (at + count > MAX_BYTES) throw new RangeError("collection copy limit exceeded");
    if (at + count > bytes.length) {
      const grown = new Uint8Array(Math.max(2 * bytes.length, at + count));
      grown.set(bytes);
      bytes = grown;
    }
  }

  function tag(value) {
    reserve(1);
    bytes[at++] = value;
  }

  function length(value) {
    reserve(4);
    new DataView(bytes.buffer).setUint32(at, value, true);
    at += 4;
  }

  function text(value) {
    if (value.length > MAX_BYTES) throw new RangeError("collection copy limit exceeded");
    if (typeof value === "string" && /[\uD800-\uDFFF]/u.test(value)) {
      throw new TypeError("invalid Unicode in collection");
    }
    const data = typeof value === "string" ? encoder.encode(value) : value;
    length(data.length);
    reserve(data.length);
    bytes.set(data, at);
    at += data.length;
  }

  function item(value) {
    if (value === undefined) return tag(HOLE);
    if (value === null) return tag(NIL);
    if (typeof value === "boolean") value = value ? "1" : "0";
    if (typeof value === "number" || typeof value === "bigint") value = String(value);
    if (typeof value === "string" || value instanceof Uint8Array) {
      tag(TEXT);
      return text(value);
    }
    collection(value);
  }

  function property(object, key) {
    const descriptor = Object.getOwnPropertyDescriptor(object, key);
    if (!descriptor) return undefined;
    if (!("value" in descriptor)) throw new TypeError("cannot copy an accessor");
    return descriptor.value;
  }

  function collection(value) {
    if (!value || typeof value !== "object" || refs.has(value) ||
        (!Array.isArray(value) && ![null, Object.prototype].includes(Object.getPrototypeOf(value)))) {
      throw new TypeError("expected an array or plain record");
    }
    if (path.has(value)) throw new TypeError("cyclic collection");
    if (path.size >= 32) throw new RangeError("collection copy limit exceeded");
    path.add(value);
    if (Array.isArray(value)) {
      const size = value.length;
      if (size > slots) throw new RangeError("collection copy limit exceeded");
      slots -= size;
      tag(ARRAY);
      length(size);
      for (let i = 0; i < size; i++) item(property(value, i));
    } else {
      const keys = Object.keys(value);
      if (keys.length > slots) throw new RangeError("collection copy limit exceeded");
      slots -= keys.length;
      tag(RECORD);
      const start = at;
      length(0);
      let count = 0;
      for (const key of keys) {
        const field = property(value, key);
        if (field === undefined) continue;
        count++;
        text(key);
        item(field);
      }
      new DataView(bytes.buffer).setUint32(start, count, true);
    }
    path.delete(value);
  }

  collection(root);
  return bytes.subarray(0, at);
}

// The reactor validates size, depth, types and UTF-8 keys before returning
// this buffer. A record has no prototype, even when a key is "__proto__".
export function decodeCollection(bytes, decode) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
  let at = 0;
  function length() {
    const size = view.getUint32(at, true);
    at += 4;
    return size;
  }
  function text() {
    const size = length();
    const data = bytes.subarray(at, at + size);
    at += size;
    return decode(data);
  }
  function item() {
    switch (bytes[at++]) {
      case HOLE: return undefined;
      case NIL: return null;
      case TEXT: return text();
      case ARRAY: {
        const result = new Array(length());
        for (let i = 0; i < result.length; i++) {
          const value = item();
          if (value !== undefined) result[i] = value;
        }
        return result;
      }
      case RECORD: {
        const result = Object.create(null);
        const size = length();
        for (let i = 0; i < size; i++) result[text()] = item();
        return result;
      }
      default: throw new Error("invalid collection copy");
    }
  }
  return item();
}
