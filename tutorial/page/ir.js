// The IR of the editor's program beside it: which ops a clause compiles to, where they branch, and
// a program that is stopped between two of them. `docs/design/architecture.md`, "The IR view", has
// what the interpreter writes.

import { Runner } from "./runner.js";
import { byId, make } from "./workbench.js";

/** How long the reader has stopped typing, in milliseconds, before the listing is made again. */
const TYPING = 300;

const PARTS = `
  <div class="bar" role="group" aria-label="Stepping">
    <button data-step="op" title="Runs one op">Step op</button>
    <button data-step="clause" title="Runs to the next clause, into a call">Step clause</button>
    <button data-step="over" title="Runs to the next clause, over a call">Step over</button>
    <button data-step="go" title="Runs to the next breakpoint">Continue</button>
  </div>
  <div id="listing" role="listbox" aria-label="IR" tabindex="0"></div>
  <p id="ir-help">Press an op's or a line's number for a breakpoint. Point at an op to see its
    clause, the clauses that belong with it, and its branches.</p>
  <div id="values" hidden>
    <section><h2>Registers</h2><dl id="registers"></dl></section>
    <section><h2>Variables</h2><dl id="variables"></dl></section>
  </div>`;

const LISTING_FAILED = "This program does not parse, so it has no IR. Run it to see why.";
const TOO_LONG = "This program is too long to list its IR.";
const CANNOT_STEP = "This browser cannot pause a program, so it cannot step one.";

/** An op's text as nodes: its name, and its fields with their names set back. */
function opText(text) {
  const [name, ...fields] = text.split(" ");
  return [make("b", "", name), ...fields.flatMap((field) => {
    const [, key, value] = /^(\w+=)?(.*)$/.exec(field);
    return [" ", ...(key ? [make("i", "", key)] : []), value];
  })];
}

/** A value as the program has it: a string in quotes, any other object by its name. */
function valueText({ text, string, more }) {
  const shown = `${text}${more ? "…" : ""}`;
  return string ? `'${shown}'` : shown;
}

/** One pair of a name and a value for each of `values`, those that `before` lacks marked. */
function pairs(values, before) {
  return values.flatMap(([name, value]) => {
    const text = valueText(value);
    const changed = before !== null && before.get(name) !== text;
    return [make("dt", "", name), make("dd", changed ? "changed" : "", text)];
  });
}

export class IrView {
  /** Fills `pane` with the IR of what is in `bench`. */
  constructor(pane, bench) {
    pane.innerHTML = PARTS;
    this.pane = pane;
    this.bench = bench;
    this.list = byId("listing");
    this.bodies = [];
    /** Each op's row, by its body's key and its place. */
    this.rows = new Map();
    this.selected = null;
    this.breakpoints = { lines: new Set(), ops: new Set() };
    /** The place the program is stopped at, and what it showed there. */
    this.stop = null;
    this.before = { registers: null, variables: null, frame: null };
    this.asked = 0;
    /** Whether the listing is another one than the editor's program has. */
    this.stale = false;
    this.typing = null;

    this.buttons = [...pane.querySelectorAll("[data-step]")];
    for (const button of this.buttons) {
      button.addEventListener("click", () => this.step(button.dataset.step));
    }
    this.list.addEventListener("click", (event) => this.pressed(event));
    this.list.addEventListener("pointerover", (event) => this.show(this.rowOf(event)));
    this.list.addEventListener("pointerleave", () => this.show(this.selected));
    this.list.addEventListener("keydown", (event) => this.typed(event));
    byId("gutter").addEventListener("click", (event) => {
      if (!this.open) return;
      const line = this.bench.rows.gutter.indexOf(event.target) + 1;
      if (line > 0) this.toggle(this.breakpoints.lines, line);
    });
    document.addEventListener("selectionchange", () => {
      if (this.open && document.activeElement === bench.editor) this.follow(bench.line);
    });
    bench.runEnded = () => this.ended();
  }

  get open() {
    return !this.pane.hidden;
  }

  /** Shows the pane, or hides it. A program that is stopped runs on once the pane is gone. */
  toggleOpen() {
    this.pane.hidden = this.open;
    this.pane.parentElement.classList.toggle("stepped", this.open);
    if (this.open) {
      this.setButtons();
      this.markBreakpoints();
      return this.refresh();
    }
    if (this.stop) this.bench.running.step("go");
    this.leave();
    for (const name of ["breakpoint", "lit", "with"]) this.bench.mark(name, []);
    return Promise.resolve();
  }

  /** The program is another one: its lines' breakpoints stay, and its ops' go. */
  edited() {
    this.breakpoints.ops.clear();
    clearTimeout(this.typing);
    if (this.open) this.typing = setTimeout(() => this.refresh(), TYPING);
  }

  /** Lists the program's IR again. */
  async refresh() {
    clearTimeout(this.typing);
    this.asked += 1;
    const asked = this.asked;
    let listing;
    try {
      listing = await this.bench.runner.listing(this.bench.program) ?? { failed: TOO_LONG };
    } catch (error) {
      listing = { failed: `The interpreter failed: ${error.message}` };
    }
    // The listing of a program that has changed since is on its way.
    if (asked !== this.asked) return;
    this.stale = this.stop !== null;
    if (this.stale) return;
    if (listing.bodies) this.showBodies(listing.bodies);
    else this.explain(listing.failed ?? LISTING_FAILED);
  }

  explain(message) {
    this.bodies = [];
    this.rows.clear();
    this.selected = null;
    this.list.replaceChildren(make("p", "", message));
    this.show(null);
  }

  // The listing.

  /** Shows `bodies`, each with its ops. */
  showBodies(bodies) {
    this.bodies = bodies;
    this.rows.clear();
    this.selected = null;
    this.arrows = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    this.arrows.setAttribute("aria-hidden", "true");
    this.list.replaceChildren(this.arrows, ...bodies.map((body) => this.section(body)));
    this.show(null);
    this.markBreakpoints();
  }

  section(body) {
    const section = make("section", "", make("h2", "", body.name));
    section.setAttribute("role", "group");
    section.setAttribute("aria-label", body.name);
    if (body.ops.length === 0) section.append(make("p", "", "This body is too large to compile."));
    let clause = null;
    body.ops.forEach((op, at) => {
      if (op.end !== undefined) clause = at;
      else if (clause !== null && at >= body.ops[clause].end) clause = null;
      const row = make("div", op.end === undefined ? "op" : "op clause");
      row.id = `op-${body.key}-${at}`;
      row.setAttribute("role", "option");
      Object.assign(row, { body, at, clause });
      const number = make("button", "at", String(at));
      number.tabIndex = -1;
      number.title = "Breakpoint";
      const text = make("span", "text", ...opText(op.text));
      if (op.source !== undefined) {
        text.prepend(make("span", "line", String(op.line)), make("span", "source", op.source));
      }
      if (op.names !== undefined) text.append(make("span", "names", op.names));
      row.append(number, text);
      this.rows.set(this.name(body.key, at), row);
      section.append(row);
    });
    return section;
  }

  name(key, at) {
    return `${key}:${at}`;
  }

  row(body, at) {
    return this.rows.get(this.name(body.key, at));
  }

  rowOf(event) {
    return event.target.closest?.(".op") ?? null;
  }

  pressed(event) {
    const row = this.rowOf(event);
    if (!row) return;
    if (event.target.classList.contains("at")) {
      this.toggle(this.breakpoints.ops, this.name(row.body.key, row.at));
    } else this.select(row);
  }

  select(row) {
    this.selected = row;
    this.list.setAttribute("aria-activedescendant", row.id);
    row.scrollIntoView({ block: "nearest" });
    this.show(row);
  }

  typed(event) {
    const rows = [...this.rows.values()];
    const at = rows.indexOf(this.selected);
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1 }[event.key];
    if (next !== undefined) {
      event.preventDefault();
      if (rows[next]) this.select(rows[next]);
    } else if ((event.key === " " || event.key === "Enter") && this.selected) {
      event.preventDefault();
      this.toggle(this.breakpoints.ops, this.name(this.selected.body.key, this.selected.at));
    }
  }

  /** Marks what belongs to the op of `row`: the ops of its clause, the clauses that make one
   * construct with it, and where it comes from and goes. With `null`, marks nothing. */
  show(row) {
    if (row === this.shown && row?.isConnected) return;
    this.shown?.setAttribute("aria-selected", "false");
    this.shown = row;
    for (const name of ["lit", "within", "with", "target", "origin", "active"]) {
      for (const marked of this.list.querySelectorAll(`.${name}`)) marked.classList.remove(name);
    }
    this.arrows?.replaceChildren();
    if (!row) {
      this.bench.mark("lit", []);
      this.bench.mark("with", []);
      return;
    }
    const { body, at, clause } = row;
    row.classList.add("active");
    row.setAttribute("aria-selected", "true");
    const own = body.key !== "interpret";
    const partners = clause === null ? [] : (body.ops[clause].with ?? []);
    const mark = (from, end, name) => {
      for (let op = from; op < end; op += 1) this.row(body, op).classList.add(name);
    };
    if (clause !== null) mark(clause, body.ops[clause].end, "lit");
    if (partners.length > 0) mark(partners[0], body.ops[partners.at(-1)].end, "within");
    for (const partner of partners) this.row(body, partner).classList.add("with");
    const lines = (ops) => (own ? ops.map((op) => body.ops[op].line) : []);
    this.bench.mark("lit", lines(clause === null ? [] : [clause]));
    this.bench.mark("with", lines(partners));
    for (const target of body.ops[at].to) this.arrow(row, this.row(body, target), "target");
    body.ops.forEach((op, origin) => {
      if (op.to.includes(at)) this.arrow(this.row(body, origin), row, "origin");
    });
  }

  /** Draws the branch from one row to the other, and marks the one at its far end as `name`. */
  arrow(from, to, name) {
    if (!from || !to) return;
    (name === "target" ? to : from).classList.add(name);
    const box = this.arrows.getBoundingClientRect();
    const middle = (row) => {
      const { top, height } = row.getBoundingClientRect();
      return top - box.top + height / 2;
    };
    const [start, end] = [middle(from), middle(to)];
    // A longer branch turns further out, so that two do not run on one line.
    const out = 22 - Math.min(16, 4 + Math.abs(end - start) / 40);
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("class", name);
    path.setAttribute("d", `M26 ${start}H${out}V${end}H25M21 ${end - 4}l5 4l-5 4`);
    this.arrows.append(path);
  }

  /** Marks the ops of the clauses on `line`, where the cursor is in the editor. */
  follow(line) {
    const [main] = this.bodies.flatMap((body) => body.ops.flatMap((op, at) => (
      op.line === line && body.key !== "interpret" ? [this.row(body, at)] : [])));
    if (!main || main === this.selected) return;
    this.selected = main;
    this.show(main);
    main.scrollIntoView({ block: "nearest" });
  }

  // Breakpoints.

  toggle(among, breakpoint) {
    if (!among.delete(breakpoint)) among.add(breakpoint);
    this.markBreakpoints();
  }

  markBreakpoints() {
    this.bench.mark("breakpoint", [...this.breakpoints.lines]);
    for (const [name, row] of this.rows) {
      const set = this.breakpoints.ops.has(name);
      row.classList.toggle("breakpoint", set);
      row.setAttribute("aria-checked", set);
    }
  }

  // Stepping.

  setButtons() {
    const running = this.bench.running !== null && !this.stop;
    for (const button of this.buttons) {
      button.disabled = running || !Runner.canAsk();
      if (!Runner.canAsk()) button.title = CANNOT_STEP;
    }
  }

  /** Runs on as `word` says, or starts the program that way. */
  step(word) {
    const command = [
      word, ...[...this.breakpoints.lines].map((line) => `L${line}`), ...this.breakpoints.ops,
    ].join(" ");
    if (!this.bench.running) {
      this.before = { registers: null, variables: null, frame: null };
      this.bench.run({ stopped: (stop) => this.stopped(stop) });
    }
    const { running } = this.bench;
    this.leave();
    byId("state").textContent = "Running";
    running.step(command);
  }

  stopped(stop) {
    this.stop = stop;
    if (stop.body) this.replace(stop.body);
    const row = this.rows.get(this.name(stop.key, stop.at));
    row?.classList.add("here");
    if (row) this.select(row);
    const line = row && row.clause !== null ? row.body.ops[row.clause].line : null;
    this.bench.mark("here", line && stop.key !== "interpret" ? [line] : []);
    const depth = stop.depth > 1 ? `, ${stop.depth - 1} deep in calls` : "";
    byId("state").textContent = `Stopped before op ${stop.at}${depth}`;
    this.showValues(stop);
    this.setButtons();
  }

  /** Puts the ops that the program runs in place of those listed: a `TRACE` compiles a body again,
   * and the string of an `INTERPRET` comes only now. */
  replace(body) {
    const known = this.bodies.find(({ key }) => key === body.key);
    const same = known && known.ops.length === body.ops.length
      && known.ops.every((op, at) => op.text === body.ops[at].text);
    if (same && body.key !== "interpret") return;
    const name = known?.name ?? "INTERPRET";
    const others = this.bodies.filter((each) => each !== known);
    const at = known ? this.bodies.indexOf(known) : others.length;
    this.stale = true;
    this.showBodies(others.toSpliced(at, 0, { ...body, name }));
  }

  showValues({ key, depth, registers, variables }) {
    const frame = `${key} ${depth}`;
    // Another body or level has other registers and variables, all of which would read as new.
    const before = this.before.frame === frame ? this.before : { registers: null, variables: null };
    const held = registers.flatMap((value, at) => (value ? [[`r${at}`, value]] : []));
    const named = variables.map(({ name, value }) => [name, value]);
    byId("registers").replaceChildren(...pairs(held, before.registers));
    byId("variables").replaceChildren(...pairs(named, before.variables));
    const texts = (values) => new Map(values.map(([name, value]) => [name, valueText(value)]));
    this.before = { registers: texts(held), variables: texts(named), frame };
    byId("values").hidden = false;
    byId("ir-help").hidden = true;
  }

  /** The program runs on, so it is nowhere. */
  leave() {
    this.stop = null;
    this.list.querySelector(".here")?.classList.remove("here");
    this.bench.mark("here", []);
    this.setButtons();
  }

  ended() {
    this.leave();
    this.before = { registers: null, variables: null, frame: null };
    byId("values").hidden = true;
    byId("ir-help").hidden = false;
    if (this.open && this.stale) this.refresh();
  }
}
