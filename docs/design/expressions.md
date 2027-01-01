# Expressions as a term graph

Each code body holds its expressions in one flat arena of nodes in post-order (`Exprs`, in
`src/parse/src/exprs.rs`), which the parser builds and the compiled engine runs, so that no pass
over an expression recurses once per term (#609, #69). This note states the representation, how
the parser builds it, how the compiler and the driver use it, and what the tests pin. What has not
landed is listed under [Open steps](#open-steps).

## Problem

An expression held as a tree of boxed nodes is walked one native frame per level by every pass
that recurses over it. The parser's operator loop is iterative, so it builds a left-deep chain of
any length, and a pass that recurses over that chain once per term (compiling it, planning its
variables, writing and reading its image, the derived `Debug`, `PartialEq` and `Clone` of #69,
evaluating it) needs as many native frames as the chain has terms.

That is a defect against the language, not only a crash. `r[expr.index.nesting]` says that many
terms side by side at one level are not nesting and have no limit. A compile that recurses once per
node aborts the process on a long flat chain, and an evaluator that bounds its own recursion
raises 11.1 for a program the rule says runs.

The owner has ruled out rewriting each recursive walker with an explicit stack or worklist. Each
such rewrite fixes one walker, the next walker written is recursive again because recursion is the
natural way to walk a tree, and the worklists encode the control flow of the walk by hand in a
different way each time. The arena is a representation on which the natural way to write a walk
is a loop, so a deep walk is not something a new pass has to remember to avoid.

### Rules this design serves

The owner has ruled on these points (`decisions.md`, "Deep expressions are fixed by their
representation"):

* **An expression has no size limit.** A long input takes long to process, and that is all: no
  length of chain, no run of prefix operators and no depth of parentheses or argument lists raises
  11.1. The only nesting that keeps a limit is routine calls nested at run time (see
  [The nesting rule](#the-nesting-rule)). Chains and prefix runs have no limit; parentheses and
  argument lists still count against `MAX_EXPR_DEPTH` until step 6.
* **The fixed widths of the compiled form are resource limits, not language rules.** Register
  indices are `u16` and the arena's ids and offsets `u32`. An expression that needs more of either
  than the width holds raises Error 5, system resources exhausted, and so does a body that fills
  any other width of the compiled form (see [Where Error 5 is raised](#where-error-5-is-raised)).
  The bound is set by the implementation, as the depth of routine calls is set by the
  interpreter's stack, and no rule of the language puts it there, so it raises 5 and not 11.1.
* **There is one evaluator.** Every expression runs on the compiled ops, traced or not, in a
  program, in an `INTERPRET` string or as a `::CONSTANT` value.
* **A malformed expression raises an error that describes a fault present in its text.** Which of
  several faults is reported, and so which code and subcode, need not be ooRexx's. This is the
  rule `decisions.md` states for the checks of one operation, applied to the parser.

## Representation

Each code body owns one arena of expression nodes, `CodeBody::exprs`, beside its instructions (one
arena per body, not per clause, by the owner's ruling). An instruction names each of its
expressions by `ExprId`, the index of the expression's root in its body's arena. A `Fragment` for
`INTERPRET` holds a body and so an arena of its own. The `::CONSTANT` value of a directive, the one
expression outside any code body, holds an arena of its own in `ConstantValue::Expression`.

```rust,ignore
pub struct ExprId(NonZeroU32);       // ExprId(n) is nodes[n - 1]; Option<ExprId> is four bytes

pub struct Exprs {
    nodes: Vec<Node>,                // post-order
    edges: Vec<ExprId>,              // the children of the nodes with a list of them
    bytes: Vec<u8>,                  // literal and call-target bytes, by range
}

pub struct Node {
    kind: NodeKind,
    start: u32, end: u32,            // byte range in the retained source
    first: ExprId,                   // the first node of this node's subtree
    parent: Option<ExprId>,          // None for the root of an expression slot
    position: u32,                   // this node's index among its parent's children
}

pub enum NodeKind {
    Literal(BytesRange),
    Constant(SymbolId), Variable(SymbolId), Stem(SymbolId), Compound(SymbolId),
    DotVariable(SymbolId),
    VariableReference { symbol: SymbolId, stem: bool },
    ClassResolver { namespace: SymbolId, name: SymbolId },
    Omitted,
    Prefix { op: PrefixOp, operand: ExprId },
    Binary { op: Operator, left: ExprId, right: ExprId },
    Call { target: CallTarget, args: EdgeRange },
    QualifiedCall { namespace: SymbolId, name: SymbolId, args: EdgeRange },
    Message { name: Selector, cascade: bool, scoped: bool, children: EdgeRange },
    List(EdgeRange),
    Logical(EdgeRange),
}
```

`Node`'s size is fixed by an assertion in `exprs.rs`, as `Op`'s is in `ir.rs`. The points that
matter:

* **Children are indices, and every child is a node.** A call's arguments, a list's items, a
  logical list's parts and a message's receiver, scope and arguments are a range of `edges`, in
  source order. An omitted argument or list item is an `Omitted` node, not a `None`: an omitted
  position has its own place in the evaluation order (it owes an empty `>A>` line in a call), and
  a node is what gives it one. The parser drops trailing omitted arguments; a list keeps them
  (`(1,)~size` is 2).
* **A message's children are one range**: the receiver first, then the `:scope` override where
  `scoped`, then the arguments. That is the order they are evaluated in.
* **`VariableReference` is a leaf.** Its operand is never evaluated, only named, so it is not a
  child; the symbol and whether it is a stem are the node's payload. The scans that collect the
  symbols an expression names read that payload: the plan's `note` gives the symbol its variable
  slot, and `watched` counts it among the variables a `GUARD ... WHEN` watches
  (`r[instr.guard.when.exposed]`), so `GUARD ON WHEN check(>x)`, whose only variable is the
  reference, is accepted where `x` is exposed. Neither reads the variable. `ClassResolver` is a
  leaf too.
* **Every node is addressable by its id.** An op names a node by its `ExprId`, which addresses any
  node of the body. An address that is a route from the slot's root would have a width, past
  which a node has no address; an id has none.
* **The AST is plain owned Rust data** ([D13](architecture.md#d13-syntax-trees)). The arena is three vectors.

`Debug`, `PartialEq` and `Clone` are derived on `Exprs`, and over flat vectors they are loops. An
instruction's `Debug` prints ids; a test that wants an expression's text uses `Exprs::shape` (see
[Rendering](#rendering)).

A body-wide arena lets an op name a node by one `u32` and keeps instructions small; it makes an
instruction meaningless without its body, so a test that compares instructions compares bodies.

The `u32` ids and offsets are the arena's only fixed widths. By the ruling above a body whose nodes
or offsets do not fit them raises Error 5 when it is parsed, with no subcode: the error table has
none under 5 for this, and 5.900 is the user-defined one. The builder does not do that yet: it
stops with a panic (`ExprId::after` and `offset` in `exprs.rs`), which step 6 replaces.

### Invariants

`Exprs::check` verifies these, and `CodeBody::check` runs it against the roots of every
instruction's expression slots:

1. **Children before parents.** Every child's id is less than its parent's.
2. **A subtree is a contiguous range, in evaluation order.** The nodes of the subtree rooted at `n`
   are exactly `first(n)..=n`, and their order is the order in which evaluation completes them:
   post-order, children left to right.
3. **A tree, not a DAG.** Every node is the child of exactly one parent, or is the root of exactly
   one expression slot of one instruction. No node is unreachable.
4. **`parent` and `position` agree with the parents' child lists.**
5. **An `Omitted` node sits only at an argument or list-item position.** Its parent is a `Call`, a
   `QualifiedCall`, a `List`, or a `Message` at a child position after the receiver and the scope,
   and it is never the root of an expression slot.
6. **What a node indexes outside the arena is in range.** Its span runs forwards and ends within
   the source text, each symbol id it holds is below the symbol table's length, and each byte and
   edge range lies within the arena.
7. **Every node is one the parser builds where it stands.** A message has its receiver, and its
   scope where it is scoped; a comma list has an item and is a root; no `Binary` node holds `\`.
   `CodeBody::check` also refuses an instruction the parser never builds
   (`Inconsistent::UnparsedInstruction`), so the compiler meets only shapes it has ops for.

The check runs in debug builds after each program is parsed (`program.rs`); in every build when
`program_from_image` reads an image; when the built-in library's image is built (see [The
image](#the-image)); and over every program of the corpus and the library in
`every_body_of_the_corpus_and_the_library_passes_the_validator`. It reads through bounds-checked
lookups, so any arena answers rather than panicking.

Invariant 2 is what every walk below leans on. It makes "the subtree of `n`" a slice, so a
question about a subtree is a scan of that slice, and running a subtree is a loop over it.

## Construction

The expression parser (`src/parse/src/expression.rs` and `expression/reading.rs`) is written by hand
and reads by operator precedence ([D10](architecture.md#d10-scanner-and-parser)). It keeps three stacks on the heap: the operators that wait
for their right operand, the parentheses, brackets and argument lists that are open, and the items
read so far in them. An operator is applied once its right operand is known and the operator after
it does not bind tighter. That pushes each node into the arena once its children are there
(`Exprs::push`), which is post-order. No tree exists at any point. The builder sets `first`,
`parent` and `position` and widens the span from children that already exist, in constant work per
child.

Nothing in it recurses, neither per operator nor per level of parentheses, so an expression costs
no native stack. It counts the levels of parentheses, brackets and argument lists and raises 11.1
past `MAX_EXPR_DEPTH` (see [The nesting rule](#the-nesting-rule)).

### Two parses that are easy to lose

Two readings do not follow from the grammar as one would write it down, and the parser keeps them:

* **Messages to a variable reference.** A message after `>a` goes to the whole prefixed value
  (`r[expr.terms.message.reference]`): `- >a~value` is `(- >a)~value`, and with `a = 3` it raises
  97.1 because `VALUE` is sent to `-3`, where `- (>a~value)` prints `-3`. The names of these
  messages are also read as keywords where a keyword may end the expression, so `do i = 1 to >a~for`
  is 19.909 at translation, where `do i = 1 to b~for` sends `FOR`.
* **A message instruction starts with its term.** A clause that starts with a prefix `+`, `-` or `\`
  is a command: `-2~abs` is a command whose expression is `-(2~abs)`, where `(-2)~abs` is a message
  instruction. A term that took no message is rewound out of the arena, which is how a bare `f(1)`
  clause stays a command.

### Where the order is not the text's

The arena's order is evaluation order, so two instructions (`body/instructions.rs`) push a node
before the text after it is parsed:

* **`name op= expr`.** The read of the target, the left operand, is pushed before the value is
  parsed, since it is evaluated first. The assignment target is a separate leaf, the root of its
  own slot.
* **`term op= expr`** for a message term. The left operand is a copy of the whole term, which is
  evaluated twice (once as the operand, once as the assignment's receiver and arguments). The copy
  is the term's range pushed again with its ids rebased (`Exprs::copy`), before the value is
  parsed: a loop over a slice.

### Trial parses rewind the arena

A trial parse that is discarded would leave nodes behind. The builder has `mark()` and
`rewind(mark)`, and a discard rewinds to the mark taken before the trial, as it moves the token
reader back: a term that turns out to be no message instruction. A missed rewind leaves an
unreachable node, which invariant 3 catches.

## Walking the arena

Every pass over an expression after the parser takes one of these forms, and none of them recurses
(the module documentation of `exprs.rs` lists them):

* **A scan.** A question of the form "does the subtree of `n` contain a node of this kind" is one
  pass over `Exprs::range(n)`. `value_only`, `calls_nothing`, `watched` and the plan's
  `note` are scans.
* **A forward attribute.** A property computed from the children is one loop over the range in
  index order, which sees every child before its parent.
* **A backward attribute.** A property handed down from the parent is one loop over the range in
  reverse index order, which sees every parent before its children.
* **Compilation with a value stack.** Compiling a subtree is a loop over its range in index order.
  Each node takes its operands from the stack and leaves its value on it. Work a parent does
  between two of its children (a call's `PushArg` and `>A>` line after an argument, a message's
  scope check after the scope term) is emitted when the loop reaches that child's root, which
  knows its `parent` and `position`. No node has work to do before its first child; a position
  that would need some is a node of its own, which is why an omitted argument is `Omitted`.

### A value stack is not a recursion stack

The last form keeps a stack, and the owner's ruling is against walkers that replace recursion with
a hand-kept stack, so the difference has to be real. It is: the two stacks hold different things.

A worklist walker of a tree keeps **control state**: which children of which node are still to be
visited, and what to do with each result when it returns. That state is the shape of the
recursion, rebuilt by hand, and the order of the walk depends on what was pushed in what order.

The loop here keeps **no control state**. Where it is in the walk is the index and nothing else,
because the order of the walk is the order of the slice; invariant 2 has already done the work a
worklist does. What the stack holds is **data**: the values computed and not yet consumed, exactly
the operands of the operators still to come. That is the stack an expression evaluator needs
whatever the representation, and the compiler hands out registers from a compile-time stack
(`Registers`) for it. For a left-deep chain the stack holds two entries however long the chain
is; it grows only with values that wait while a nested operand runs, and its height is bounded by
the register width (see [IR compilation](#ir-compilation)).

### Keeping recursion unnatural

An `ExprId` can still be passed to a function that calls itself on the children; nothing in Rust
forbids it. What the arena changes is that nothing invites it:

* There is no owned tree to pattern-match into. A node's children are ids, and `Exprs` offers
  `range`, `ids`, per-node operand ids, the slots of an argument list (`items`) and the parts of a
  message send (`message`). `ExprRef` names a node and its arena, and hands out no view of its
  children.
* Every derived trait and the image codec are over flat vectors, so no derive generates
  recursion.
* Small-thread tests run long chains through the parser, the compiler, the driver, the renderer
  and the scans (see [Testing](#testing)). A new pass that recurses over expressions and is reached
  by ordinary programs fails them.

## Consumers

### IR compilation

`compile_slot` in `ir/compile.rs` is one forward loop over the slot's range, with a pending stack
of one entry per node that has run and whose parent has not. A node's result lands in the register
of its first operand, or in a fresh register for a node with none; its other operands' registers
are released after its op. So the left operand of a binary node lands in `dst` and only the right
takes a register, and a left-deep chain costs two registers however long it runs. A prefix node
writes into its operand's register, a message into its receiver's, and a call into its first
argument's: the arguments are on the driver's argument stack by the time the call op writes. The
slot's first node takes the `dst` the caller passes, so the root's value ends there.

An `Omitted` node takes no register, unless it is the slot's first node, where it takes `dst`. A
call or list whose first position is omitted releases its arguments' registers once they are
pushed, and its result takes the lowest of them, which the op writes only after reading its
arguments. Otherwise `f(,,,x)` would hold a register per omitted position.

The ops interleaved between children come from the child-root events: `PushArg` and
`TraceArgument` after each argument's root (an `Omitted` node pushes `ARG_OMITTED`), and
`SendScope` after a message's scope term. The trace echoes (`TraceLiteral`, `TraceRead`,
`TraceOperator`, `TracePrefix`, `TraceFunction`) follow their node's op, which is the post-order
the loop visits in.

Every node kind the parser builds has ops, so no check of a slot's shape stands before its
emission. A node the compiler has no op for (a dyadic `\`, a comma list below a root) is one the
parser never builds and `Exprs::check` refuses, and meeting it ends the run loudly
(`Refused::Operand`). Ops that address a node carry its `ExprId`: `CallArgs`, `TraceFunction`,
`Reference` and `ClassAt`. `Op` is 16 bytes.

**Deep nesting and the register width.** Register indices are `u16`, so `Op` stays 16 bytes. The
register allocator is stack-disciplined (`Registers`' mark and release), so what the width bounds
is the number of values pending at once in one clause, not the number a body computes. A value
pending for a nested operand holds its register for as long as that operand runs: the left operand
of `1 + (1 + (1 + ...))`, the receiver of `a~m(a~m(...))`, the first argument of
`f(1, f(1, ...))`, whose register the call's result takes. Deep right nesting of that kind reaches
the width, and so does a wide call: each argument goes to the driver's argument stack after its
root but holds its register until the call, send or list op runs. A flat chain does not, because
it holds two registers however long it runs.

A slot that needs more registers than the width holds raises Error 5, with no subcode. If
generated code ever meets it, values past the width could be parked on the driver's argument stack
and taken back before the op that consumes them, without widening `Op`.

Every other width a program can fill raises Error 5 too. Two refusals stay loud errors, since each
means the compiler is wrong: `ValidOps`'s check for a register operand outside the chunk's register
count, and a node or instruction shape the parser never builds (`Refused::Operand`).

#### Where Error 5 is raised

A body is compiled whole when it is first entered under a trace setting: `run_activation` takes the
body's chunk before it runs the first clause. A refusal turned into a condition at that point would
be raised before the body's own `SIGNAL ON SYNTAX` is set, and would refuse a body for a clause it
never reaches. So the widths (`ir/widths.rs`) split by what they bound
(`Width::bounds_a_clause`):

* **A width of one clause raises when that clause runs.** These are the registers, the arguments
  of one call or send (with the `ARRAY` items of a `RAISE`, `THROW` or `FORWARD` and the targets of
  a `USE ARG` with a default) and the entries of one `PARSE` template. The clause compiles, in
  place of its ops, to its region and one op, `Op::Exhausted`, that raises `SYNTAX 5` at the
  clause: it is traced as the clause is, the body's own `SIGNAL ON SYNTAX` traps it, and a clause
  that never runs never raises.

  A refused clause is rolled back by compiling the body again. Compiling a clause writes the
  body-wide tables (the constants, the arithmetic hints, the send and call sites) and tables
  indexed by later instructions, so the compile keeps one mark per instruction instead of undoing
  each table. A clause that passes a width of one clause is marked, with the clauses it owns, and
  the attempt goes on collecting: the register top goes back to where the clause opened, every
  later clause that refuses is marked too, and the attempt's output is discarded. The compiler
  then compiles the body again from the start, where a marked clause emits only its region and the
  raising op. A fresh attempt leaves nothing of a refused clause in any table, by construction.
  Whether a clause passes a width of one clause depends only on the clause and the register top it
  opens at, and a marked clause leaves that top where it found it, so a collected clause refuses in
  the next attempt too; each marked clause records the top it refused at, and a debug build asserts
  every later attempt opens it there. A body with no refused clause compiles once, and one with
  refused clauses twice. The body-wide widths are checked against an attempt that collected
  nothing, so a dead clause that was refused cannot exhaust a body-wide table. The module
  documentation in `ir/compile.rs` gives the full argument.

  Registers count what is pending in the clause and what an enclosing `DO`, `LOOP` or
  `SELECT CASE` holds across its body, so a clause nested in enough loops can pass the width with
  little of its own. A `DO`, `LOOP` or `SELECT CASE` whose own header registers do not fit raises
  at its header clause, and the clauses that read what the header would have recorded compile to
  the same op: the `END` of such a loop, and the listed `WHEN`s and the `END` of such a
  `SELECT CASE`. A block with CATCH or FINALLY clauses opens its guard ahead of a refused header as
  it does ahead of one that compiled, since the guard covers the header's expressions
  (`r[instr.catch.covers]`): its CATCH clauses catch the 5, and its `END` is not refused. An `IF`
  or `WHEN` whose condition does not fit refuses only its own clause.
* **A width of the whole body refuses the body before it runs.** These are the op stream, the
  instructions, the constant table, and the arithmetic and send sites, each counted over the
  body. Call ops have no width: one past the 65,535 indices of the call sites takes no site and
  resolves its target at each call, so a body with more calls than that runs, as in ooRexx. The
  widths raise `SYNTAX 5` when the body is entered, in the activation that enters it, before
  any clause of the body runs, as a syntax error in an external routine is raised at the `CALL`
  that reaches it: the caller's `SIGNAL ON SYNTAX` traps it. For an `INTERPRET` string it is
  raised at the `INTERPRET` instruction, where the running body's trap sees it. A main program that
  passes one ends with Error 5 before its first clause, and its report names no program or line
  (`Error 5:`), since no clause of the body has a position yet. A body is compiled once per trace
  setting, and a traced chunk carries trace ops, so a body near a width can fit under one setting
  and not another.

### The plan, and the other scans

The plan's `note` scans the slot's range in index order. A post-order and a pre-order walk meet the
leaves in the same order, the source order, so the plan numbers slots by first appearance; the
only non-leaf work in `note` (a call that names `TRACE`) sets a flag and does not depend on order.
`watched`, `value_only` and `calls_nothing` are scans of the same kind. `compares_as_text`
looks only at a node and its direct children, and `share_tail_key` at the target node and
`calls_nothing`'s answer for the value.

### Reusing immutable compiler artifacts

An interpreter keeps its own variable bindings, objects and runtime memo state. A retained parsed
program, on the other hand, is immutable and carries no object from any interpreter. Its compiler
artifacts follow the same boundary:

* `PlanShape` holds the variable numbering, source positions, compound decomposition and trace
  analysis inputs. `Plan` owns the pool hints, exposed-name and USE LOCAL memo cells and last
  chunk. INTERPRET's fragment is built and remapped against its enclosing frame, not shared.
* `ChunkCode` holds the validated instruction stream, register count, clause openings, constants,
  and the layout of runtime memo tables. It contains neither a heap reference nor a mutable
  memo. Prepared PARSE literals are typed carried text values. `Chunk` owns the per-instance
  interned values, resolved calls and sends, quickening hints, plain-clause state, program holds,
  and JIT state. Each entry creates fresh runtime tables even when it reuses code.
* The process cache keys these immutable shapes by the identity of the retained parse and body
  ordinal. Code is also keyed by chunk trace setting and whether external trace changes were
  settled. An externally switchable trace retires only the interpreter's own chunks; it asks for
  the other immutable variant. The compiler's reduced-width tests bypass the code cache.
* Only the built-in library and parses admitted to the existing process source cache can leave
  artifacts behind; a source evicted from that cache loses its artifact entries. A weak identity
  does not retain the parse. A changed source or a different read form receives a different
  identity. The two artifact caches each allow at most 2,048 entries and an estimated 8 MiB of
  owned table allocations (in addition to bounded entry bookkeeping). Oversize artifacts run
  normally without being retained. When either cap is exceeded, eviction makes room for a batch
  of insertions: it removes the least recently used entries until both occupancies are at most
  three quarters of their caps after insertion, or until one large artifact fits on its own.
  Concurrent first users can duplicate compilation, but the fork-aware cache lock is not held
  while compiling or creating fresh memo state.
* Native buffer compilation (`NewMethod`, `NewRoutine`, `LoadPackageFromData`) and packages
  compiled from source lines use the same bounded parse cache. The executable read form includes
  its name and appends the synthetic directive before retaining the parse. Each creation still
  installs a fresh package, executable identities and prologues as required; a package already
  held by that instance's requires cache is answered without parsing again.
  The same 128-entry source cache also remembers buffers seen only once, even if no parse is
  retained for them. Many distinct one-shot buffers can evict frequently used file parses and
  their derived compilation artifacts, so workloads of this shape may lose cache hits.

### One evaluator

There is no tree-walking evaluator: `eval.rs` holds the operators over values the compiled ops hand
it, and every expression runs on compiled ops, traced or not. A chunk is compiled under the trace
setting in force and the trace echoes are ops, so traced code runs the same ops as untraced code
with its echo ops among them. What an expression runs as depends on where it is evaluated:

* **A clause's own expressions** compile into the clause's region: the slot's ops, then the op that
  does the clause's work from the register they filled (for example `Store`, `Say`, `Return`,
  `Queue`, `Signal`, `CallNamed`, `CallTarget` and `CallDynamic`, the send ops of a message
  instruction, `CaseTest` for a `WHEN CASE` value, `UseArg`, `RaisePart`, `ForwardPart`,
  `ExecValue` and `ExecWith`). An instruction that compiles to one `Op::Exec` runs its step
  function in `Interp::exec_instruction`. A `PARSE` template's operands that are not a literal or
  a simple variable compile between the template walk's ops (`ParseBegin`, `ParseRun`), each
  before the run that reads it; the walk stops at a message-term target, whose receiver and
  arguments compile next as those of a message instruction, and a `Send` sends its setter before a
  run goes on. Where results are traced or the target has a `:scope`, each argument has its
  `TargetArgument` line instead, and `AssignTarget` sends the setter. A `USE ARG` message-term target compiles the same way after
  its `UseArg` `Hold`.
* **A comma list** compiles each item followed by its test: `ConditionJump` where the list
  branches, and `ListDecide` where it is a value the clause goes on to read. The test raises 34.6
  for an item that is not `0` or `1`, and the list stops at its first false item.
* **A `WHILE` or `UNTIL` condition** that only reads values, is not a comma list and is in a
  clause that echoes no values runs from the chunk's side table (`Chunk::conditions`), which the
  loop's header runs on each test without leaving the step. Every other one compiles into the
  loop's test region, between the header's region and the body: `LoopTest` opens the header
  clause, the condition's ops follow (a comma list's items each followed by its `ListDecide`),
  and `LoopTested` decides the pass. The pass boundary jumps to the region. Under interactive
  debug the region pauses as the `DO` clause does.
* **A `GUARD ... WHEN` condition** compiles into the `GUARD`'s own clause, behind its `Op::Exec`,
  which answers `ExecOutcome::Proceed` where a test is due, and the region ends in
  `Op::GuardTest`. Where the condition is false, the test releases the lock and takes the clause
  back to the `Op::Exec`, which waits for a change to a watched variable, or tests again where one
  changed while the condition ran. The run of the `GUARD` the `Op::Exec` opened waits on the
  activity's `guard_tests` until its test takes it; a failure in the condition ends it in
  `Interp::blame_failed_test`.
* **No step function evaluates an expression in the middle of its work** any more: every
  expression of a clause runs in the clause's own stream or, for a `WHILE` or `UNTIL` condition
  the side table does not take, in the loop's test region. A value region (the slot's ops and
  `Op::Answer`, run by `Interp::run_value`) is now only the whole stream of a value chunk
  (below). A lookup that finds no region is a compiler defect, which `Loud::value_region_missing`
  reports.
* **An `ADDRESS env command WITH ...`** issues its command across ops of its clause, so the
  expressions of its own redirections run in the clause's stream like any other: its
  expression's ops, then `CommandOpen` (the string request, the `>>>` line and the
  configuration the environment has stored), then for each stream, `INPUT`, `OUTPUT`, `ERROR`,
  the ops of that stream's own expression and a `Redirect` that resolves it, and last
  `ExecWith`, which issues the command. The command opened and the streams resolved so far
  wait on the activity between those ops (`redirect::Issue`), where they are roots; an op that
  finds no command its clause opened is a compiler defect, which `Loud::command_not_opened`
  reports.
* **An expression outside any body's chunk** runs as a value chunk (`ir::compile_value`), a chunk
  of one value region: a `::CONSTANT` value, compiled unsettled and against `Plan::default()`
  (`install/constant_expression.rs`); and a stored `ADDRESS ... WITH` redirection, compiled at each
  command against the code that stored it (`redirect.rs`).

A call resolves its target once its arguments have run, since its arguments' ops come before the
call op (`CallArgs`, `CallNamed`, `CallDynamic`) that resolves it: an argument that adds the
routine to the package is seen, and a failed resolution is reported only if no argument raised
first. A qualified call's namespace lookup comes after its arguments too (#994).

A call or send in flight enters `Interp::enter_call_level`, which counts the level for `StackSpan`
and checks the stack, not the count: a level whose callee runs Rexx code pushes an activation, and
the activation limit is checked before that push, so it bounds those levels; the stack check
bounds the rest.

### The JIT

The `jit` feature's code generator (`ir/drive/jit_host.rs`) reads the op stream, not expressions:
it reads a node only through an id an op or an instruction carries (an assignment target's kind,
which is a leaf), never by walking a subtree. Each op has an arm of its own in its step match: a
native step, a `Step::Op` the driver runs from inside the compiled loop (`CallTarget`,
`CallDynamic`, `CaseTest`, and `UseArg` for a target with no default; a loop holding a target with a
default stays with the driver), or a refusal with the reason (`Answer`, which only a value region
holds, past the body's last op; `GuardTest` and `ListDecide`, which move inside their clause). The match's catch-all arm refuses the whole loop
without saying so, so an op left to it costs speed silently; the pull request that adds an op
names it there. The `jit` CI job builds the feature, so a type change the host misses fails there.

`INTERPRET`ed code is never compiled by the JIT, as `decisions.md` records.

### Rendering

A golden renders a node address as the node's id (`node=N`). `Exprs::shape`
(`exprs/shape.rs`), which renders a subtree as an S-expression for parser tests, writes each byte
of its output once, into one buffer. Building each node's string from its children's strings would
copy a child's whole text again at every ancestor, which for a left-deep chain is quadratic. The
S-expression is in pre-order and the arena in post-order, so the renderer places the text by
offsets, in three loops of the forms above:

* a forward attribute gives each node the length of its rendering: its own pieces and its
  children's lengths;
* a backward attribute gives each node its offset in the output: a parent, which the reverse loop
  reaches before its children, hands each child its offset;
* one loop over the range writes each node's own pieces at their offsets.

The buffer is allocated once at the root's length, and the work is linear in the output.

### The image

The image (`src/parse/src/image.rs`, layout `RXPARSED`) writes a body's arena as its vectors, each
a loop. It is the parser's image, which the interpreter's build writes for the built-in library and
which `program_from_image` reads for a library caller. `rexxc`'s compiled program file
(`compiled.rs`) holds the program's source, not a parsed image, and has a format version of its
own.

**An image of another format is refused, and its reader parses the text.** Both readers,
`program_from_image` and `program_from_static_image`, take the source text with the image, check
the image against it, and answer `None` for an image of another format, of other text, cut short
or carrying more; the module documents `None` as the caller's cue to parse the text. The built-in
library does that (`enter_library_program`). No decoder of an older format is kept: the image is a
cache of a parse, rebuilt from the text it is checked against.

**A decoded arena is checked before anything uses it.** The decoder checks each id and range
against the vectors it has read, then `program_from_image` runs `Program::check` over every body
and `::CONSTANT` expression, so an arena whose ids are in range but whose roots, subtree ranges,
or parent or position links disagree is refused like any image that does not fit, and the caller
parses the text. **Built-in bodies are checked when the library image is built.** The built-in
image leaves each body encoded until it is first read (`Body`), and that decode skips the check,
as it skips the text fingerprint in a release build, so a run pays nothing for it. Instead
`correxxt-lib`'s build script writes the image through `checked_program_image`, which runs the
check in every profile and fails the build where an invariant breaks.

## Shared subterms

`t.k = t.k + 1` builds the tail key of `t.k` twice in the arena, and #598 and #604 recover the
sharing at run time with a held key (`share_tail_key`). The arena does not share nodes: a read and
a write naming one tail-key node would break invariant 3, and with it the rule that a subtree is a
range evaluated once in index order. Sharing needs its own design: a node kind for a value computed
once and read twice, and the conditions under which the sharing is not observable, which are the
ones #598 states. It is also not always allowed: `term op= expr` evaluates the term twice, and
sharing it would change how many times its arguments run.

## The nesting rule

`r[expr.index.nesting]` gives nesting a limit the specification does not fix, raising `SYNTAX 11.1`
for parentheses nested too deep when the text is read and for routine calls nested too deep when
the call is made; many terms side by side at one level are not nesting. The parser counts
parentheses and argument lists together against `MAX_EXPR_DEPTH` (50,000) and raises 11.1 past it.
Chains and runs of prefix operators count nothing.

The ruling that an expression has no size limit removes that count: neither the parser nor any later
pass recurses per level, so the limit has nothing left to protect. What is left then is the register
width of [IR compilation](#ir-compilation): an expression nested to the right deeply enough raises
Error 5, a resource running out, like memory. The rule's new text and what else changes with it are
under step 6.

## Library embedders on small stacks (#69)

#69, closed on 2026-12-13, asked for two things: `Debug`, `PartialEq` and `Clone` that do not
overflow on a deep tree, and a parser that does not exhaust a small caller's stack before its depth
counter raises 11.1.

The arena closes the first: `Debug`, `PartialEq`, `Clone`, `Drop` and the image codec are loops over
flat vectors and use no stack per level, on any thread.

The second was left open when #69 closed, and the parser that uses no native stack per nesting level
closed it: any expression up to `MAX_EXPR_DEPTH` parses on a default thread.

Running a program nests native frames for what is nested at run time, routine calls among them, and
that depth has the interpreter's own limit and stack probe; it is the run-time limit the nesting
rule keeps, not an expression question.

## Testing

Each test below fails if the loop it covers is replaced by a recursion, or if the behaviour it
names moves.

* **Long chains on a small stack.** In `src/correxxt/src/tests/resources.rs`, on the stack of
  `run_program_on_stack`: `a_long_flat_chain_compiles_and_prints`,
  `a_long_flat_chain_traces_every_term_under_trace_i`, `a_long_flat_chain_guards_a_method`,
  `a_long_chain_whose_leftmost_term_is_a_call_prints` and `a_long_prefix_chain_compiles_and_prints`.
  `calls_nothing_scans_a_deep_chain_on_a_small_stack` (`ir/compile/tests.rs`) covers the scan alone.
  `a_long_flat_chain_passes_through_every_pass_and_the_image_on_a_small_thread` takes one chain
  through the parser, the validator, the program image written and read back, the plan, the
  compiler, the renderer, the driver and the trace, on a thread of the same size.
* **The parser and the traits on a default thread** (`src/parse/tests/deep.rs`):
  `a_long_chains_body_clones_compares_formats_and_drops_on_a_default_thread`,
  `a_long_prefix_chain_parses_on_a_default_stack_thread` and
  `a_long_guard_condition_parses_on_a_default_stack_thread`. In `exprs/tests.rs`,
  `a_long_chain_clones_compares_formats_and_drops_on_a_small_thread` and
  `a_long_chain_and_a_deep_nesting_render_on_a_small_thread`.
* **Precedence and grouping.** `src/correxxt/tests/precedence.rs` compares the value or error of
  4,240 generated expressions with those recorded from ooRexx in `corpus/expr/precedence.tsv`.
* **The invariants.** `every_body_of_the_corpus_and_the_library_passes_the_validator`, and in
  `exprs/tests.rs` one test per way to break an invariant (a moved `first`, a gap between children,
  a root left out or passed twice, a broken `parent` or `position`, a misplaced `Omitted`, a span or
  symbol out of range). `an_operator_assignment_reads_its_target_before_its_value`,
  `a_message_operator_assignment_copies_its_term_before_its_value` and
  `a_discarded_message_trial_leaves_no_node_behind` pin the reorderings and the rewind.
* **The image boundary** (`image/tests.rs`): `a_format_3_image_is_refused_and_its_text_parses` reads
  a checked-in image of an older format beside its text;
  `an_image_whose_arena_is_inconsistent_is_refused` edits a parsed program so that every id stays in
  range but the arena is inconsistent, one edit per case; and
  `a_checked_image_is_refused_for_an_inconsistent_arena` and `a_built_in_image_is_not_validated` pin
  where the check runs.
* **Error 5.** `ir/width_tests.rs` raises a `SYNTAX` condition with code 5 for each width a program
  can reach, from an oversized input where that is cheap and otherwise with the width lowered under
  `cfg(test)`; `a_nest_of_pending_calls_past_the_registers_raises_5_at_the_clause` nests pending
  calls past the register width under `MAX_EXPR_DEPTH`;
  `a_refused_clause_leaves_no_entry_in_any_table` and
  `independent_refused_clauses_are_found_in_one_attempt` pin the rollback; and
  `the_width_cases_run_as_recorded` runs the programs under `ir/width_cases` (`clause`, `body`,
  `constant`) with lowered widths and compares their output with what is recorded there.
* **What the parser keeps.** `prefix_operators_before_a_reference_apply_before_its_messages` and
  `a_keyword_ends_an_expression_inside_the_messages_to_a_reference` (`tests/expressions.rs` of
  `correxxt-parse`) pin the messages to a variable reference, and
  `r[expr.terms.message.reference]`'s examples check them in the spec run. The
  `constant_expression_*`, `class_constant_expression_*` and `directive_constant_expression_*`
  corpus programs pin `::CONSTANT` values on both paths.
* **The order of a call's resolution.** `qualified_calls_resolve_after_arguments_in_every_shape`
  (`eval/tests.rs`) runs a qualified call in each shape a call takes (a function call in a value, a
  `CALL` instruction, an argument of `CALL (expr)`): an argument that rebinds the namespace reaches
  the new package, an argument that creates it is seen, and an argument that raises takes precedence
  over a namespace or routine that does not resolve.

Performance is checked by instruction counts against the pinned binary (`performance.md`).

## Open steps

Each step is a pull request that builds and passes on its own.

6. **No nesting limit.** `MAX_EXPR_DEPTH` goes (public in `correxxt-parse`, so this breaks its API,
   and `tests/deep.rs` uses it). An arena past its `u32` widths
   raises Error 5 instead of panicking. The step changes `r[expr.index.nesting]` so that
   parentheses, argument lists, prefix operators and message sends nest to any depth and an
   expression that keeps more values pending than the interpreter holds raises `SYNTAX 5`, while
   routine calls nested at run time keep their limit and 11.1. With it change the list of system
   faults and the note on 5 in `spec/src/conditions/errors.md`, a new Deviation in
   `spec/src/deviations.md` (ooRexx raises 11.1 for parentheses nested past its own limit, and
   correxxt reads them), the 11.1 row of `corpus/errors/parse-errors.tsv`, which `tests/errors.rs`
   then takes as an accepted program, and the Parsing section of `architecture.md`. Because it
   changes a rule, its Deviation and a corpus row, this step needs its own ruling when it is picked
   up. Its tests: parentheses, `f(f(f(...)))` and a mix of argument lists nested past
   `MAX_EXPR_DEPTH` parse, compile, run and trace on a default thread; `1 + (1 + (...))`,
   `a~m(a~m(...))` and `f(1, f(1, ...))` nested past the register width raise Error 5 at their
   clause; and the builder, with its id width lowered under `cfg(test)`, raises Error 5 rather than
   panicking.