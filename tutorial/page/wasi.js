// The part of WASI preview 1 that correxxt.wasm calls, over files kept in memory. A run gets its
// own `Wasi`, so nothing that a program leaves behind reaches the next run.
//
// Standard input and a sleep can take time. `readInput` and `sleep` may answer a promise, which
// suspends the module where the browser has JavaScript Promise Integration (`run`).

const OK = 0, BADF = 8, EXIST = 20, INVAL = 28, ISDIR = 31, NOENT = 44, NOSYS = 52, NOTDIR = 54,
  NOTEMPTY = 55, SPIPE = 70;
const CHARACTER_DEVICE = 2, DIRECTORY = 3, REGULAR_FILE = 4;
const ALL_RIGHTS = 0x1fffffffn;
const O_CREAT = 1, O_DIRECTORY = 2, O_EXCL = 4, O_TRUNC = 8;
const FD_APPEND = 1;
const RIGHT_READ = 2n, RIGHT_WRITE = 64n;

const utf8 = new TextEncoder();
const text = new TextDecoder();

/** What `proc_exit` throws to leave the module. */
class Exit {
  constructor(status) {
    this.status = status;
  }
}

/** A file's bytes, which grow as a program writes. */
class File {
  constructor(bytes = new Uint8Array()) {
    this.type = REGULAR_FILE;
    this.buffer = bytes;
    this.size = bytes.length;
    this.modified = this.accessed = Date.now();
  }

  bytes() {
    return this.buffer.subarray(0, this.size);
  }

  resize(size) {
    if (size > this.buffer.length) {
      const grown = new Uint8Array(Math.max(size, this.buffer.length * 2, 256));
      grown.set(this.bytes());
      this.buffer = grown;
    } else if (size < this.size) {
      this.buffer.fill(0, size, this.size);
    }
    this.size = size;
  }

  write(bytes, at) {
    if (at + bytes.length > this.size) this.resize(at + bytes.length);
    this.buffer.set(bytes, at);
    this.modified = Date.now();
  }
}

class Directory {
  constructor() {
    this.type = DIRECTORY;
    this.entries = new Map();
    this.size = 0;
    this.modified = this.accessed = Date.now();
  }
}

/** Standard input, output or error, or another end of the page's: `write(bytes)` takes what is
 * written to it, and `read()` answers its next input, or `null` at the end. */
class Device {
  constructor({ write, read }) {
    this.type = CHARACTER_DEVICE;
    this.write = write;
    this.read = read;
    this.unread = new Uint8Array();
    this.size = 0;
    this.modified = this.accessed = 0;
  }
}

export class Wasi {
  /**
   * @param {object} host
   * @param {string[]} host.args the command's words, its name first
   * @param {Object<string, string>} [host.env]
   * @param {Object<string, string|Uint8Array>} [host.files] each file's text by its full path
   * @param {(number: 1|2, bytes: Uint8Array) => void} host.write takes output, or error output
   * @param {() => Uint8Array|null|Promise<Uint8Array|null>} host.readInput answers the next
   *   input, or `null` at its end
   * @param {(milliseconds: number) => void|Promise<void>} [host.sleep]
   * @param {Object<string, {write: Function, read: Function}>} [host.devices] more devices, each
   *   by its name in `/dev`, with functions as `write` without its number and `readInput`
   */
  constructor({ args, env = {}, files = {}, write, readInput, sleep = () => {}, devices = {} }) {
    this.args = args.map((arg) => utf8.encode(`${arg}\0`));
    this.env = Object.entries(env).map(([name, value]) => utf8.encode(`${name}=${value}\0`));
    this.sleep = sleep;
    const standard = {
      stdin: { write() {}, read: readInput },
      stdout: { write: (bytes) => write(1, bytes), read: readInput },
      stderr: { write: (bytes) => write(2, bytes), read: readInput },
    };
    this.root = new Directory();
    const dev = new Directory();
    for (const [name, ends] of Object.entries({ ...standard, ...devices })) {
      dev.entries.set(name, new Device(ends));
    }
    this.open = Object.keys(standard)
      .map((name) => ({ node: dev.entries.get(name), at: 0, append: false }));
    this.open.push({ node: this.root, at: 0, append: false, preopened: true });
    this.root.entries.set("tmp", new Directory());
    this.root.entries.set("dev", dev);
    for (const [path, content] of Object.entries(files)) {
      const bytes = typeof content === "string" ? utf8.encode(content) : content.slice();
      this.makeParent(path).set(path.split("/").pop(), new File(bytes));
    }
  }

  makeParent(path) {
    let node = this.root;
    for (const name of path.split("/").slice(0, -1).filter(Boolean)) {
      if (!node.entries.has(name)) node.entries.set(name, new Directory());
      node = node.entries.get(name);
    }
    return node.entries;
  }

  /** Where `path` leads from `node`: the entry, and the directory that has it or could. */
  find(node, path) {
    const trail = [node];
    const names = path.split("/").filter((name) => name && name !== ".");
    for (const [at, name] of names.entries()) {
      const here = trail.at(-1);
      if (name === "..") {
        if (trail.length > 1) trail.pop();
        continue;
      }
      if (here.type !== DIRECTORY) return { error: NOTDIR };
      const next = here.entries.get(name);
      if (at === names.length - 1) return { node: next, parent: here, name };
      if (!next) return { error: NOENT };
      trail.push(next);
    }
    return { node: trail.at(-1) };
  }

  /**
   * Runs `module` to its end and answers its exit status. Where the browser can suspend the
   * module, input and sleeps may answer promises; elsewhere they must answer at once.
   */
  async run(module) {
    const imports = { ...this.calls() };
    const suspends = Wasi.canSuspend();
    if (suspends) {
      for (const name of ["fd_read", "poll_oneoff"]) {
        imports[name] = new WebAssembly.Suspending(imports[name]);
      }
    }
    const instance = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: imports });
    this.memory = instance.exports.memory;
    const start = instance.exports._start;
    try {
      await (suspends ? WebAssembly.promising(start) : start)();
      return 0;
    } catch (thrown) {
      if (thrown instanceof Exit) return thrown.status;
      throw thrown;
    }
  }

  /** Whether this browser can suspend a module that waits for input. */
  static canSuspend() {
    return "Suspending" in WebAssembly && "promising" in WebAssembly;
  }

  view() {
    return new DataView(this.memory.buffer);
  }

  bytesAt(at, length) {
    return new Uint8Array(this.memory.buffer, at, length);
  }

  textAt(at, length) {
    return text.decode(this.bytesAt(at, length));
  }

  /** The buffers of an `iovec` array. */
  buffers(at, count) {
    const view = this.view();
    return Array.from({ length: count }, (_, index) =>
      this.bytesAt(view.getUint32(at + index * 8, true), view.getUint32(at + index * 8 + 4, true)));
  }

  putStat(at, node) {
    const view = this.view();
    const time = (stamp) => BigInt(Math.trunc(stamp)) * 1000000n;
    this.bytesAt(at, 64).fill(0);
    view.setUint8(at + 16, node.type);
    view.setBigUint64(at + 24, 1n, true);
    view.setBigUint64(at + 32, BigInt(node.size), true);
    view.setBigUint64(at + 40, time(node.accessed), true);
    view.setBigUint64(at + 48, time(node.modified), true);
    view.setBigUint64(at + 56, time(node.modified), true);
  }

  setTimes(node, accessed, modified, flags) {
    const chosen = (stamp, set, now, old) =>
      flags & now ? Date.now() : flags & set ? Number(stamp / 1000000n) : old;
    node.accessed = chosen(accessed, 1, 2, node.accessed);
    node.modified = chosen(modified, 4, 8, node.modified);
  }

  /** Writes strings one after another, with a table of where each starts. */
  putStrings(strings, table, at) {
    const view = this.view();
    for (const [index, bytes] of strings.entries()) {
      view.setUint32(table + index * 4, at, true);
      this.bytesAt(at, bytes.length).set(bytes);
      at += bytes.length;
    }
    return OK;
  }

  putSizes(strings, count, size) {
    const view = this.view();
    view.setUint32(count, strings.length, true);
    view.setUint32(size, strings.reduce((sum, bytes) => sum + bytes.length, 0), true);
    return OK;
  }

  /** Copies what `source` holds into the buffers, and answers how much. */
  scatter(source, at, count) {
    let taken = 0;
    for (const buffer of this.buffers(at, count)) {
      const piece = source.subarray(taken, taken + buffer.length);
      buffer.set(piece);
      taken += piece.length;
    }
    return taken;
  }

  readFrom(file, position, at, count, done) {
    const taken = this.scatter(file.bytes().subarray(Math.min(position, file.size)), at, count);
    this.view().setUint32(done, taken, true);
    return taken;
  }

  takeInput(device, at, count, done) {
    const taken = this.scatter(device.unread, at, count);
    device.unread = device.unread.subarray(taken);
    this.view().setUint32(done, taken, true);
    return OK;
  }

  writeTo(entry, position, at, count, done) {
    let written = 0;
    for (const buffer of this.buffers(at, count)) {
      if (entry.node.type === CHARACTER_DEVICE) {
        if (buffer.length > 0) entry.node.write(buffer.slice());
      } else {
        entry.node.write(buffer, position + written);
      }
      written += buffer.length;
    }
    this.view().setUint32(done, written, true);
    return written;
  }

  calls() {
    const opened = (fd) => this.open[fd];
    const withFile = (fd, act) => {
      const entry = opened(fd);
      if (!entry) return BADF;
      return entry.node.type === DIRECTORY ? ISDIR : act(entry);
    };
    /** Runs `act` with where a path leads from the open directory `fd`. */
    const at = (fd, path, length, act) => {
      const entry = opened(fd);
      if (!entry) return BADF;
      if (entry.node.type !== DIRECTORY) return NOTDIR;
      const found = this.find(entry.node, this.textAt(path, length));
      return found.error ?? act(found);
    };
    const existing = (act) => (found) => (found.node ? act(found) : NOENT);
    const removed = (type, wrong) => existing(({ node, parent, name }) => {
      if (!parent || (node.type === DIRECTORY) !== (type === DIRECTORY)) return wrong;
      if (node.type === DIRECTORY && node.entries.size > 0) return NOTEMPTY;
      parent.entries.delete(name);
      return OK;
    });
    const refused = () => NOSYS;
    return {
      args_get: (table, to) => this.putStrings(this.args, table, to),
      args_sizes_get: (count, size) => this.putSizes(this.args, count, size),
      environ_get: (table, to) => this.putStrings(this.env, table, to),
      environ_sizes_get: (count, size) => this.putSizes(this.env, count, size),
      clock_res_get: (_clock, to) => {
        this.view().setBigUint64(to, 1000n, true);
        return OK;
      },
      clock_time_get: (clock, _precision, to) => {
        const now = clock === 0 ? performance.timeOrigin + performance.now() : performance.now();
        this.view().setBigUint64(to, BigInt(Math.trunc(now * 1000)) * 1000n, true);
        return OK;
      },
      random_get: (to, length) => {
        for (let done = 0; done < length; done += 65536) {
          crypto.getRandomValues(this.bytesAt(to + done, Math.min(65536, length - done)));
        }
        return OK;
      },
      sched_yield: () => OK,
      proc_exit: (status) => {
        throw new Exit(status);
      },
      poll_oneoff: (subscriptions, events, count, done) => {
        // The interpreter sleeps on one clock and nothing else.
        const view = this.view();
        if (count !== 1 || view.getUint8(subscriptions + 8) !== 0) return NOSYS;
        const clock = view.getUint32(subscriptions + 16, true);
        const absolute = view.getUint16(subscriptions + 40, true) & 1;
        let wait = Number(view.getBigUint64(subscriptions + 24, true)) / 1e6;
        if (absolute) {
          wait -= clock === 0 ? performance.timeOrigin + performance.now() : performance.now();
        }
        const finish = () => {
          this.bytesAt(events, 32).fill(0);
          this.view().setBigUint64(events, this.view().getBigUint64(subscriptions, true), true);
          this.view().setUint32(done, 1, true);
          return OK;
        };
        const slept = this.sleep(Math.max(0, wait));
        return slept instanceof Promise ? slept.then(finish) : finish();
      },

      fd_prestat_get: (fd, to) => {
        if (!opened(fd)?.preopened) return BADF;
        this.view().setUint32(to, 0, true);
        this.view().setUint32(to + 4, 1, true);
        return OK;
      },
      fd_prestat_dir_name: (_fd, to) => {
        this.bytesAt(to, 1).set(utf8.encode("/"));
        return OK;
      },
      fd_fdstat_get: (fd, to) => {
        const entry = opened(fd);
        if (!entry) return BADF;
        this.bytesAt(to, 24).fill(0);
        const view = this.view();
        view.setUint8(to, entry.node.type);
        view.setUint16(to + 2, entry.append ? FD_APPEND : 0, true);
        // A terminal is a character device without the right to seek.
        const rights = entry.node.type === CHARACTER_DEVICE ? RIGHT_READ | RIGHT_WRITE : ALL_RIGHTS;
        view.setBigUint64(to + 8, rights, true);
        view.setBigUint64(to + 16, ALL_RIGHTS, true);
        return OK;
      },
      fd_fdstat_set_flags: (fd, flags) => withFile(fd, (entry) => {
        entry.append = (flags & FD_APPEND) !== 0;
        return OK;
      }),
      fd_filestat_get: (fd, to) => {
        if (!opened(fd)) return BADF;
        this.putStat(to, opened(fd).node);
        return OK;
      },
      fd_filestat_set_size: (fd, size) => withFile(fd, ({ node }) => {
        if (node.type !== REGULAR_FILE) return INVAL;
        node.resize(Number(size));
        return OK;
      }),
      fd_filestat_set_times: (fd, accessed, modified, flags) => {
        if (!opened(fd)) return BADF;
        this.setTimes(opened(fd).node, accessed, modified, flags);
        return OK;
      },
      fd_close: (fd) => {
        if (!opened(fd)) return BADF;
        if (fd > 2) delete this.open[fd];
        return OK;
      },
      fd_renumber: refused,
      fd_sync: (fd) => (opened(fd) ? OK : BADF),
      fd_datasync: (fd) => (opened(fd) ? OK : BADF),
      fd_advise: () => OK,
      fd_allocate: refused,
      fd_seek: (fd, offset, whence, to) => withFile(fd, (entry) => {
        if (entry.node.type !== REGULAR_FILE) return SPIPE;
        const next = [0, entry.at, entry.node.size][whence] + Number(offset);
        if (next < 0) return INVAL;
        entry.at = next;
        this.view().setBigUint64(to, BigInt(next), true);
        return OK;
      }),
      fd_tell: (fd, to) => withFile(fd, (entry) => {
        if (entry.node.type !== REGULAR_FILE) return SPIPE;
        this.view().setBigUint64(to, BigInt(entry.at), true);
        return OK;
      }),
      fd_read: (fd, buffers, count, done) => withFile(fd, (entry) => {
        if (entry.node.type === REGULAR_FILE) {
          entry.at += this.readFrom(entry.node, entry.at, buffers, count, done);
          return OK;
        }
        const device = entry.node;
        if (device.unread.length > 0) return this.takeInput(device, buffers, count, done);
        const take = (input) => {
          device.unread = input ?? device.unread;
          return this.takeInput(device, buffers, count, done);
        };
        const input = device.read();
        return input instanceof Promise ? input.then(take) : take(input);
      }),
      fd_pread: (fd, buffers, count, position, done) => withFile(fd, ({ node }) => {
        if (node.type !== REGULAR_FILE) return SPIPE;
        this.readFrom(node, Number(position), buffers, count, done);
        return OK;
      }),
      fd_write: (fd, buffers, count, done) => withFile(fd, (entry) => {
        const position = entry.append ? entry.node.size : entry.at;
        entry.at = position + this.writeTo(entry, position, buffers, count, done);
        return OK;
      }),
      fd_pwrite: (fd, buffers, count, position, done) => withFile(fd, (entry) => {
        if (entry.node.type !== REGULAR_FILE) return SPIPE;
        this.writeTo(entry, Number(position), buffers, count, done);
        return OK;
      }),
      fd_readdir: (fd, to, length, cookie, done) => {
        const entry = opened(fd);
        if (!entry) return BADF;
        if (entry.node.type !== DIRECTORY) return NOTDIR;
        const listed = [[".", entry.node], ["..", entry.node], ...entry.node.entries];
        const parts = [];
        for (const [index, [name, node]] of listed.entries()) {
          if (index < Number(cookie)) continue;
          const bytes = utf8.encode(name);
          const record = new Uint8Array(24 + bytes.length);
          const view = new DataView(record.buffer);
          view.setBigUint64(0, BigInt(index + 1), true);
          view.setUint32(16, bytes.length, true);
          view.setUint8(20, node.type);
          record.set(bytes, 24);
          parts.push(...record);
        }
        const kept = parts.slice(0, length);
        this.bytesAt(to, kept.length).set(kept);
        this.view().setUint32(done, kept.length, true);
        return OK;
      },

      path_open: (fd, _lookup, path, length, flags, rights, _inheriting, fdflags, to) =>
        at(fd, path, length, ({ node, parent, name }) => {
          if (node && flags & O_CREAT && flags & O_EXCL) return EXIST;
          if (!node) {
            if (!(flags & O_CREAT) || !parent) return NOENT;
            node = new File();
            parent.entries.set(name, node);
          }
          if (flags & O_DIRECTORY && node.type !== DIRECTORY) return NOTDIR;
          if (node.type === DIRECTORY && BigInt(rights) & RIGHT_WRITE && !(flags & O_DIRECTORY)) {
            return ISDIR;
          }
          if (flags & O_TRUNC && node.type === REGULAR_FILE) node.resize(0);
          let next = 4;
          while (this.open[next]) next += 1;
          this.open[next] = { node, at: 0, append: (fdflags & FD_APPEND) !== 0 };
          this.view().setUint32(to, next, true);
          return OK;
        }),
      path_filestat_get: (fd, _flags, path, length, to) =>
        at(fd, path, length, existing(({ node }) => {
          this.putStat(to, node);
          return OK;
        })),
      path_filestat_set_times: (fd, _lookup, path, length, accessed, modified, flags) =>
        at(fd, path, length, existing(({ node }) => {
          this.setTimes(node, accessed, modified, flags);
          return OK;
        })),
      path_create_directory: (fd, path, length) =>
        at(fd, path, length, ({ node, parent, name }) => {
          if (node) return EXIST;
          parent.entries.set(name, new Directory());
          return OK;
        }),
      path_remove_directory: (fd, path, length) =>
        at(fd, path, length, removed(DIRECTORY, NOTDIR)),
      path_unlink_file: (fd, path, length) => at(fd, path, length, removed(REGULAR_FILE, ISDIR)),
      path_rename: (fd, path, length, toFd, toPath, toLength) =>
        at(fd, path, length, existing((from) => at(toFd, toPath, toLength, (to) => {
          if (!from.parent || !to.parent) return INVAL;
          from.parent.entries.delete(from.name);
          to.parent.entries.set(to.name, from.node);
          return OK;
        }))),
      path_readlink: (fd, path, length) => at(fd, path, length, existing(() => INVAL)),
      path_link: refused,
      path_symlink: refused,
      sock_accept: refused,
      sock_recv: refused,
      sock_send: refused,
      sock_shutdown: refused,
    };
  }
}
