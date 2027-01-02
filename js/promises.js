// The callback device replies immediately with a ticket. Only the scheduler
// can request a blocking read, and there is at most one such read at a time.
export function completions(failed) {
  let next = 1;
  const pending = new Set();
  const ready = new Map();
  let wake;

  function settle(ticket, result) {
    if (!pending.delete(ticket)) return; // Cancelled or abandoned.
    ready.set(ticket, result);
    wake?.();
  }

  function start(promise) {
    if (next > 0xffffffff) throw new RangeError("too many asynchronous calls");
    const ticket = next++;
    pending.add(ticket);
    promise.then(result => settle(ticket, result));
    const bytes = Uint8Array.of(4, 0, 0, 0, 0);
    new DataView(bytes.buffer).setUint32(1, ticket, true);
    return bytes;
  }

  function take() {
    if (!ready.size) return Uint8Array.of(0);
    const [ticket, reply] = ready.entries().next().value;
    ready.delete(ticket);
    let result;
    try { result = typeof reply === "function" ? reply() : reply; }
    catch { result = failed; }
    const bytes = new Uint8Array(4 + result.length);
    new DataView(bytes.buffer).setUint32(0, ticket, true);
    bytes.set(result, 4);
    return bytes;
  }

  function wait(ms) {
    if (ready.size) return take();
    if (!pending.size) return failed;
    return new Promise(resolve => {
      let timer;
      wake = () => {
        clearTimeout(timer);
        wake = undefined;
        resolve(take());
      };
      if (ms !== 0xffffffff) timer = setTimeout(wake, ms);
    });
  }

  function discard(ticket) {
    pending.delete(ticket);
    ready.delete(ticket);
  }

  function cancelPending() {
    if (!pending.size) return false;
    for (const ticket of pending) settle(ticket, failed);
    return true;
  }

  return { start, wait, discard, cancelPending };
}

// An event source (even a host routine called by Rexx) must be able to
// await submission without waiting for the active entry to finish.
export function eventQueue(busy, dispatch, report) {
  let waiting = [];
  let scheduled = false;
  let closed = false;

  function submit(id, args) {
    if (closed) throw new Error("closed Rexx session");
    if (waiting.length >= 64) throw new RangeError("Rexx event queue full");
    waiting.push({ id, args });
    resume();
  }

  function resume() {
    if (scheduled || !waiting.length || busy()) return;
    scheduled = true;
    // Let the completed direct entry settle and its awaiting host resume
    // before reserving the session for the next queued event.
    setTimeout(async () => {
      try {
        while (waiting.length && !busy()) {
          const { id, args } = waiting.shift();
          try {
            await dispatch(id, args);
          } catch (error) {
            report(error);
          }
        }
      } finally {
        scheduled = false;
        resume();
      }
    });
  }

  return {
    submit, resume,
    discard(id) { waiting = waiting.filter(item => item.id !== id); },
    close() { closed = true; waiting = []; },
  };
}
