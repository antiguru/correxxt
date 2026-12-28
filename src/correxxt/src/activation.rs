//! One activation: everything about the frame currently executing.

use crate::Interp;
use crate::clause_clock::ClauseClock;
use crate::loaded::LoadedProgram;
use crate::options::ConditionSyntax;
use crate::plan::{BodyKey, Plan, ProgramId};
use crate::trace::TraceMode;
use correxxt_core::{HashSeed, KeyedHasher, KeyedNameMap, NameMap, ObjRef, SlotFrame};
use correxxt_num::Settings;
use correxxt_parse::{CodeBody, DirectiveKind, Program};
use rustc_hash::FxHashMap;
use std::rc::Rc;

/// How many ended activation boxes [`Interp::recycle_activation`] parks for
/// reuse.
const SPARE_ACTIVATIONS: usize = 4;

/// One enabled condition trap: `SIGNAL ON cond NAME label` or `CALL ON cond
/// NAME label`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Trap {
    /// `CALL ON` rather than `SIGNAL ON`.
    pub(crate) call: bool,
    /// The label to transfer (or call) to -- `NAME label`, or the condition's
    /// own name when `NAME` is omitted. `USER foo`'s own default is `FOO`:
    /// `signal on user foo` with a `foo:` label traps there. **`Rc<[u8]>` and
    /// not `Box<[u8]>`, which is a measurement.** A callee inherits its
    /// caller's trap table by clone, so every armed trap's label was copied on
    /// every call. Measured with the marginal method -- a `call` body run at N
    /// and 2N iterations, differenced -- one `signal on novalue` cost 423 user
    /// instructions per call over a program with no trap armed, and 319 with
    /// the label shared instead of copied. The remainder is the table and its
    /// keys, not this.
    pub(crate) label: std::rc::Rc<[u8]>,
    /// The trap is armed but held while its own `CALL ON` handler runs and
    /// its conditions with it (`crate::DelayedTrap`).
    pub(crate) delayed: bool,
    /// Not a trap in any table: an active CATCH clause that takes the
    /// condition, which a raise treats as a `SIGNAL ON` trap would be
    /// treated, so that the condition is raised as a failure for the guarded
    /// block to catch (`r[instr.catch.precedence]`).
    pub(crate) catch: bool,
}

impl Trap {
    /// The stand-in [`Interp::trap_or_catch_for`] answers where a CATCH
    /// clause takes the condition.
    ///
    /// [`Interp::trap_or_catch_for`]: crate::Interp::trap_or_catch_for
    pub(crate) fn caught() -> Trap {
        Trap {
            call: false,
            label: std::rc::Rc::from(&b""[..]),
            delayed: false,
            catch: true,
        }
    }
}

/// The condition a handler running in this activation was entered for: as much
/// of the condition object as `CONDITION()` can be answered from here.
/// ```text
/// handler          condition('C')  ->  SYNTAX
///  call clearer    condition('C')  ->  SYNTAX      inherited
///  call clearer    condition('R')              then condition('C')  ->  ''
/// handler          condition('C')  ->  SYNTAX      the callee's reset died with it
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrappedCondition {
    /// `CONDITION('C')`: the condition's own name, the same bytes
    /// [`Activation::traps`] is keyed by -- `SYNTAX`, `NOVALUE`, `USER UC`.
    pub(crate) name: Box<[u8]>,
    /// `CONDITION('I')`: the trap that fired was `CALL ON` rather than
    /// `SIGNAL ON`.
    pub(crate) call: bool,
    /// `CONDITION('D')`: the `RAISE ... DESCRIPTION` value, or `None` when
    /// the raise carried none. See [`Raised::description`] for the one
    /// condition whose description this cannot supply.
    ///
    /// [`Raised::description`]: crate::error::Raised::description
    pub(crate) description: Option<Vec<u8>>,
    /// `CONDITION('O')`: the condition object, built when the condition is
    /// trapped rather than when it is asked for. **Eagerly, and that is the
    /// observable rather than a preference:** its `STACKFRAMES` is the stack
    /// as it stood at the raise, and a `CALL ON` handler runs in a frame that
    /// did not exist then, so building it on the ask would report a stack
    /// that never was.
    ///
    /// An `ObjRef` here is reachable only through this struct, so
    /// [`Activation::object_roots`] names it -- the exhaustive destructure
    /// there guards `Activation`'s own fields and would not have caught a new
    /// one inside this type.
    pub(crate) object: Option<ObjRef>,
}

/// A unique identity for one activation, minted when it is pushed and never
/// reused for the life of an `Interp`. A later one is greater, so an activity's
/// stack is in the order of its activations' identities, outermost first.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct ActivationId(pub(crate) u64);

impl ActivationId {
    /// What stands for the host of an embedding, whose calls no activation
    /// made: less than every activation's.
    pub(crate) const HOST: ActivationId = ActivationId(0);
}

/// The `ADDRESS` environment pair an activation carries: the target a command
/// clause would be sent to, and the one a bare `ADDRESS` swaps back to.
/// ```text
/// say address()  ->  sh
/// address        ->  (no change)
/// say address()  ->  sh
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AddressState {
    /// The environment in force. `None` is the platform default.
    pub(crate) current: Option<Rc<[u8]>>,
    /// What a bare `ADDRESS` swaps `current` with.
    pub(crate) alternate: Option<Rc<[u8]>>,
}

/// What one activation remembers about an interactive-debug session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DebugState {
    /// Whether the banner has been printed: once per activation.
    pub(crate) source_traced: bool,
    /// Whether the prompt has been printed: once per period of
    /// interactive tracing in the activation.
    pub(crate) prompt_issued: bool,
    /// How many further pauses to skip, from a numeric
    /// `TRACE` given at a pause.
    pub(crate) skip: i64,
    /// Whether the pause is over: a setting changed from inside a pause ends that
    /// pause without reading another line.
    pub(crate) bypass: bool,
    /// The setting a negative skip count is suppressing, put back when the
    /// count runs out. Suppression replaces the setting outright rather than
    /// riding a flag the sink would have to test: measured, testing one cost
    /// `bench/programs/varlookup.rex` 4.4% in `instructions:u`.
    pub(crate) saved: Option<TraceMode>,
}

/// The `ADDRESS ... WITH` table an activation carries, keyed by the upcased
/// environment name.
pub(crate) type IoConfigs = NameMap<Box<[u8]>, Rc<crate::redirect::StoredIo>>;

impl AddressState {
    /// `ADDRESS env` / `ADDRESS VALUE expr`: the new target becomes current and
    /// the old current becomes the alternate.
    pub(crate) fn set(&mut self, name: Rc<[u8]>) {
        self.alternate = self.current.take();
        self.current = Some(name);
    }

    /// [`AddressState::set`] from bytes, reusing an `Rc` that already holds
    /// them.
    pub(crate) fn set_bytes(&mut self, name: &[u8]) {
        // Setting the name already in force: `set` would leave both halves
        // holding it, and the second one can be the first's own `Rc`.
        if self.current.as_deref() == Some(name) {
            self.alternate = self.current.clone();
            return;
        }
        // Setting the name last swapped out: `set` would make it current and
        // the current one alternate, which is the swap this state already has.
        if self.alternate.as_deref() == Some(name) {
            std::mem::swap(&mut self.current, &mut self.alternate);
            return;
        }
        self.set(Rc::from(name));
    }

    /// Bare `ADDRESS`.
    pub(crate) fn toggle(&mut self) {
        std::mem::swap(&mut self.current, &mut self.alternate);
    }
}

/// How far a routine activation is past the point where it could still
/// announce its own `>I>`, and whether it has.
/// ```text
/// trace l                                        announced
/// /* comment */ then trace l                     announced   (not an instruction)
/// n0 = 0 then trace l                            -
/// lbl: then trace l                              -           (a LABEL is one)
/// if 1=1 then trace l                            -
/// if 1=0 then nop; else trace l                  -
/// do 1; trace l; end                             -
/// do i = 1 to 1; trace l; end                    -
/// select; when 1=1 then trace l; end             -
/// interpret "trace l"                            announced
/// interpret "nop; trace l"                       -
/// n0 = 0 then interpret "trace l"                -
/// if 1=1 then interpret "trace l"                -
/// interpret "interpret 'trace l'"                -
/// ```
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum TraceEntry {
    /// No clause of this activation has been stepped yet.
    Pending,
    /// The clause being stepped is this activation's first, so a `TRACE`
    /// executing right now may announce.
    Allowed,
    /// External trace was switched on during the first clause of a routine.
    /// Its running activity emits the announcement before the next traced
    /// clause or before leaving the routine.
    External,
    /// A second clause has begun, or a fragment was entered from a state that
    /// could not announce. Nothing more will be announced and no `<I<` is
    /// owed.
    Spent,
    /// `>I>` has been announced, which is also the precondition for `<I<`.
    Done,
}

impl TraceEntry {
    /// The state one more stepped clause leaves this in.
    pub(crate) fn stepped(self) -> TraceEntry {
        match self {
            TraceEntry::Pending => TraceEntry::Allowed,
            TraceEntry::Allowed | TraceEntry::Spent => TraceEntry::Spent,
            TraceEntry::External => TraceEntry::External,
            TraceEntry::Done => TraceEntry::Done,
        }
    }

    /// Whether one more stepped clause changes this, which is so only before
    /// an activation's second clause.
    #[inline(always)]
    pub(crate) fn steps(self) -> bool {
        matches!(self, TraceEntry::Pending | TraceEntry::Allowed)
    }

    /// Whether a `TRACE` executing right now may announce `>I>`.
    pub(crate) fn may_announce(self) -> bool {
        matches!(self, TraceEntry::Allowed)
    }
}

/// How far one activation is through a `REPLY` ([`Activation::reply`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum ReplyState {
    /// No `REPLY` has run here. The ordinary state of every activation.
    None,
    /// A `REPLY` ran and this activation's body has since continued past it.
    /// A second `REPLY` is 98.935, and a `RETURN`/`EXIT` carrying a value is
    /// 98.936/98.937.
    Issued,
    /// A `REPLY` ran here and the rest of the body has yet to move to a new
    /// activity.
    Owed,
}

/// The clause an activation is executing, as `StackFrame~line`,
/// `~traceLine` and `RexxContext~line` report it.
#[derive(Copy, Clone)]
pub(crate) struct ClauseSnapshot {
    /// The context line number, which with no current instruction is `1`.
    pub(crate) line: usize,
    /// The `*-*` echo's own indent: the indent level times the spacing,
    /// already doubled here as `Interp::printed_indent` produces it.
    pub(crate) indent: usize,
    pub(crate) index: usize,
}

impl Default for ClauseSnapshot {
    fn default() -> ClauseSnapshot {
        ClauseSnapshot {
            line: 1,
            indent: 0,
            index: 0,
        }
    }
}

/// One activation: everything about the frame currently executing.
pub(crate) struct Activation {
    /// This activation's own identity, unique for the life of the `Interp`.
    /// See [`ActivationId`] for the two measured defects that made a depth
    /// insufficient.
    pub(crate) id: ActivationId,
    /// The program this frame is running.
    pub(crate) program: Rc<LoadedProgram>,
    /// `program`'s own id, the durable identity `Interp::programs` hands out.
    pub(crate) program_id: ProgramId,
    /// Which of `program`'s code bodies this activation is running: `None` is
    /// `program.main`, `Some(i)` is `program.directives[i]`'s own body.
    pub(crate) body: Option<usize>,
    pub(crate) plan: Rc<Plan>,
    /// Names bound after `plan` was built, and the reason this field exists is
    /// the whole answer to "does a fragment's plan work against the enclosing
    /// plan's name map".
    /// ```text
    /// interpret "zork = 42"      /* ZORK is in no instruction of this body */
    /// interpret "say zork"       /* prints 42 */
    /// ```
    pub(crate) extra: ExtraNames,
    pub(crate) frame: SlotFrame,
    /// Whether this activation is the one that must `pop_slots` [`frame`](Self::frame),
    /// and equivalently whether the pool in it is its own.
    pub(crate) owns_frame: bool,
    /// How this activation was entered -- what an instruction whose legality
    /// depends on the entry reads. [`Entry`] carries the table.
    pub(crate) entry: Entry,
    /// What `PARSE SOURCE`'s second word answers while this activation runs.
    pub(crate) call_type: CallType,
    /// `Some` exactly for an [`Entry::Method`] activation: what its
    /// `>I>`/`<I<` lines name.
    pub(crate) method_identity: Option<MethodIdentity>,
    /// Every name an `EXPOSE` in this activation bound to a scope pool on the
    /// receiving object, by the slot index that name resolves to here. `None`
    /// where it bound none: never an empty list, so that `is_some` is the
    /// whole test a variable access makes for an activation that exposes
    /// nothing. Boxed so that the mask beside the list costs the activation
    /// nothing.
    pub(crate) exposed: Option<Box<Exposures>>,
    /// How far this activation is through a `REPLY`, which is the reply-issued
    /// flag plus the `REPLIED` execution state as one value.
    pub(crate) reply: ReplyState,
    /// Whether the `REPLY` that ran here carried a value.
    pub(crate) replied_a_value: bool,
    /// What a `REPLY` leaves here while [`ReplyState::Owed`].
    pub(crate) replied: Option<Box<Replied>>,
    /// Whether this activation is performing the send of a `FORWARD` that
    /// does not `CONTINUE`, which makes it a phantom for condition delivery;
    /// whether the method is guarded; and whether this activation holds its
    /// receiver's guard lock for its scope.
    pub(crate) flags: ActivationFlags,
    /// Whether no instruction has yet been executed in this activation --
    /// where a label does not count as an instruction.
    /// ```text
    /// call sub / sub: procedure                 -> runs
    /// call sub / sub: / lbl2: / procedure       -> runs      (labels do not count)
    /// call sub / sub: nop / procedure           -> 17.1      (a NOP does)
    /// say 'main' / sub: / procedure             -> 17.1      (fell through, no call)
    /// ```
    pub(crate) first_instruction_pending: bool,
    /// How far this activation is past the point where a `>I>` could still be
    /// announced -- the "allowed" and "done" flags as one value, because the
    /// two are read together everywhere and a separate pair admits states that
    /// never arise.
    /// Written by [`Activation::set_trace_entry`] alone, which keeps
    /// `settled`.
    trace_entry: TraceEntry,
    /// Whether a clause's opening has nothing to do for this activation beyond
    /// its ordinary writes: its trace entry has taken its last step
    /// ([`TraceEntry::steps`]) and no landing inside a block is on record
    /// ([`Activation::landed_at`]). May be `false` where both hold, until the
    /// next opening finds out ([`Activation::settle`]).
    settled: bool,
    pub(crate) pc: usize,
    /// This activation's own `NUMERIC DIGITS`/`FUZZ`/`FORM`.
    pub(crate) settings: Settings,
    /// What `.RS` answers here: 0 after a command that succeeded, 1 after one
    /// that raised `ERROR` and -1 after one that raised `FAILURE`. `None`
    /// until a command runs, which `.RS` answers as its own name rather than
    /// as a number.
    pub(crate) rs: Option<i32>,
    /// Which conditions this activation raises as SYNTAX errors --
    /// `::OPTIONS <condition> SYNTAX` on its own package, minus whatever a
    /// `SIGNAL ON`/`OFF` here has turned off since.
    pub(crate) condition_syntax: ConditionSyntax,
    /// This activation's own `TRACE` setting.
    pub(crate) trace_mode: TraceMode,
    /// The interactive-debug bookkeeping this activation owns, which is why
    /// debug is scoped to a call: measured, a `trace ?r` inside an internal
    /// routine leaves the caller at `N`.
    pub(crate) debug: DebugState,
    /// This activation's own `ADDRESS` environment pair.
    /// ```text
    /// main   address()  ->  OUTER
    ///  sub   address()  ->  OUTER      inherited
    ///  sub   address              ->   sh      the caller's alternate came too
    ///  sub   address inner ; address() -> INNER
    /// main   address()  ->  OUTER      unchanged by the callee
    /// main   address              ->   sh      the caller's own alternate
    /// ```
    pub(crate) address: AddressState,
    /// The `ADDRESS ... WITH` configurations in force here, keyed by the
    /// **upcased** environment name -- `address sh with output stem o.` still
    /// redirects after a later `address SH`. `None` is the table that has not
    /// been created yet, which is every program that never writes one.
    ///
    /// Behind an `Rc` so an internal call inherits it by refcount and a write
    /// in the callee clones first: that lazy
    /// copy is what makes the inheritance one-way.
    pub(crate) io_configs: Option<Rc<IoConfigs>>,
    /// The condition traps enabled in this activation, keyed by the exact
    /// condition name a raise carries (`Raised::condition`) -- `SYNTAX`,
    /// `NOVALUE`, `USER FOO`, ...
    pub(crate) traps: TrapMap,
    /// The conditions, `RANDOM` seed and `SETLOCAL` list, allocated on the
    /// first write or inherited from the caller ([`ActivationCold::inherited`]).
    pub(crate) cold: Option<Box<ActivationCold>>,
    /// What `DATE` and `TIME` know of the clause that runs and of the elapsed time.
    pub(crate) clock: ClauseClock,
    /// The `RexxContext` this activation's `.CONTEXT` answers, built on the
    /// first ask and kept for the rest of the activation.
    pub(crate) context_object: Option<ObjRef>,
    /// The `Message` whose held send this activation made last and that has
    /// not completed: the activation's single notify object, told of a
    /// `SYNTAX` failure.
    pub(crate) notify_message: Option<ObjRef>,
    /// The clause this activation is executing. [`ClauseSnapshot`] carries
    /// where it is written and why it is carried rather than derived.
    pub(crate) clause: ClauseSnapshot,
    /// This activation's `~invocation` id, minted on the first ask.
    pub(crate) invocation: Option<u32>,
    /// The name this activation was invoked under, which `StackFrame~name` and
    /// `RexxContext~name` both answer.
    pub(crate) call_name: Option<Rc<[u8]>>,
    /// The arguments this activation was entered with, the other half of
    /// [`call_name`](Self::call_name)'s snapshot -- `StackFrame~arguments` and
    /// `RexxContext~args`.
    pub(crate) call_arguments: Option<Rc<[Option<ObjRef>]>>,
    /// The streams the builtins have opened by name in this activation,
    /// keyed by the **qualified** path, so `./a.txt` and `a.txt` are one
    /// entry. Only a method activation or the outermost program activation
    /// owns one ([`Interp::stream_table`]); every other kind, a program a
    /// caller ran included, resolves through the owner. Allocate the table
    /// when the owning activation first remembers a named stream.
    pub(crate) streams: Option<Box<StreamTable>>,
}

/// A named stream owned by an activation. A replacement may have its own
/// `CLOSE`, so the owner sends it before leaving (spec: env.security.stream.close).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamEntry {
    Opened(ObjRef),
    Replacement(ObjRef),
}

impl StreamEntry {
    pub(crate) fn object(self) -> ObjRef {
        match self {
            Self::Opened(object) | Self::Replacement(object) => object,
        }
    }
}

pub(crate) type StreamTable = NameMap<Box<[u8]>, StreamEntry>;

/// How control arrived at an activation.
/// ```text
/// entered by                       PROCEDURE first   USE LOCAL first
/// the program itself               17.1, rc 239      98.993, rc 158
/// an internal label, by CALL       runs, rc 0        99.910 at parse time
/// an internal label, as a function runs, rc 0        99.910 at parse time
/// a ::ROUTINE, by CALL             17.1, rc 239      98.993, rc 158
/// a ::ROUTINE, as a function       17.1, rc 239      98.993, rc 158
/// a ::METHOD                       17.1, rc 239      runs, rc 0
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Entry {
    /// The program's own activation, which `Interp::run` starts.
    TopLevel,
    /// A label in the running program's own source, reached by `CALL` or by
    /// a function invocation -- the one entry a `PROCEDURE` is legal in.
    InternalCall,
    /// A `::ROUTINE` directive's body, reached either way.
    Routine,
    /// A `::METHOD` directive's body, reached by a message send.
    Method,
}

/// `PARSE SOURCE`'s second word: the *calling context* the running activation
/// was entered under, which is kept as the call type and rendered straight into
/// the source string.
/// ```text
/// the program itself                          COMMAND
/// an internal label, by CALL                  the enclosing activation's
/// an internal label, as a function            the enclosing activation's
/// a ::ROUTINE, by CALL                        SUBROUTINE
/// a ::ROUTINE, as a function                  FUNCTION
/// a ::METHOD, by a message send               METHOD
/// a ::ATTRIBUTE GET or SET, by a message send METHOD
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CallType {
    /// A program run as a command, which is how the `rexx` front end starts
    /// the top-level activation.
    Command,
    /// A `::ROUTINE` body reached by `CALL`.
    Subroutine,
    /// A `::ROUTINE` body reached as a function.
    Function,
    /// A `::METHOD` or `::ATTRIBUTE` body reached by a message send.
    Method,
    /// The prologue of a file a `::REQUIRES` loaded, which runs under the
    /// `REQUIRES` call type. For example, `parse source` in such a prologue
    /// answers `LINUX REQUIRES <its own path>`.
    Requires,
}

impl CallType {
    /// The word itself, as `PARSE SOURCE` spells it.
    pub(crate) fn token(self) -> &'static [u8] {
        match self {
            CallType::Command => b"COMMAND",
            CallType::Subroutine => b"SUBROUTINE",
            CallType::Function => b"FUNCTION",
            CallType::Method => b"METHOD",
            CallType::Requires => b"REQUIRES",
        }
    }
}

/// What a `::METHOD` activation knows about the send that entered it.
pub(crate) struct MethodIdentity {
    /// The message name, already upcased by the parser -- measured,
    /// `::method MiXeD` announces `"MIXED"` and `::method "quoted"`
    /// announces `"QUOTED"`.
    pub(crate) name: Rc<[u8]>,
    /// The defining class, whose `~id` is printed unmodified -- measured,
    /// `::class 'k'` announces `with scope "k"`.
    pub(crate) scope: ObjRef,
    /// The object the send was addressed to -- `SELF`.
    pub(crate) receiver: ObjRef,
}

/// An activation's flags in one byte: whether it was forwarded, whether it runs
/// guarded, whether it holds its object's scope, and whether it is in a debug
/// pause.
#[derive(Clone, Copy, Default)]
pub(crate) struct ActivationFlags(u8);

/// Every call pushes one, so the size is pinned: a field that grows it has to
/// pay for itself on the call path (ruling R4).
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Activation>() == 392);

impl ActivationFlags {
    const FORWARDED: u8 = 1;
    const GUARDED: u8 = 2;
    const RESERVED: u8 = 4;
    const DEBUG_PAUSE: u8 = 16;
    const UNTRACED: u8 = 32;
    const EMBEDDING_START: u8 = 64;
    const LEFT_FINALLY: u8 = 128;

    /// A method activation's flags: `guarded`, and holding its lock where
    /// `reserved`.
    #[inline]
    pub(crate) fn method(guarded: bool, reserved: bool) -> ActivationFlags {
        ActivationFlags(u8::from(guarded) << 1 | u8::from(reserved) << 2)
    }

    pub(crate) fn forwarded(self) -> bool {
        self.0 & Self::FORWARDED != 0
    }

    pub(crate) fn set_forwarded(&mut self, forwarded: bool) {
        self.set(Self::FORWARDED, forwarded);
    }

    /// An `EXIT` or `RETURN` a FINALLY clause held, or an `EXIT` from a
    /// `CALL ON` handler or a called routine, has left a block: the running
    /// clause is that block's `END`, but the level ended at the clause that
    /// left the block, whose line its `<I<` frame and a stream table that
    /// fails to close report (`r[env.security.stream.close]`).
    pub(crate) fn left_finally(self) -> bool {
        self.0 & Self::LEFT_FINALLY != 0
    }

    pub(crate) fn set_left_finally(&mut self, left: bool) {
        self.set(Self::LEFT_FINALLY, left);
    }

    pub(crate) fn guarded(self) -> bool {
        self.0 & Self::GUARDED != 0
    }

    pub(crate) fn reserved(self) -> bool {
        self.0 & Self::RESERVED != 0
    }

    pub(crate) fn set_reserved(&mut self, reserved: bool) {
        self.set(Self::RESERVED, reserved);
    }

    /// Whether this activation is running a line typed at a debug pause, which
    /// the in-debug and no-tracing tests read.
    pub(crate) fn debug_pause(self) -> bool {
        self.0 & Self::DEBUG_PAUSE != 0
    }

    pub(crate) fn set_debug_pause(&mut self, paused: bool) {
        self.set(Self::DEBUG_PAUSE, paused);
    }

    /// Marks this activation as called, directly or through others, from a
    /// line typed at a debug pause, so that it traces nothing and never
    /// pauses while everything else about it runs as in a program.
    pub(crate) fn set_untraced(&mut self, untraced: bool) {
        self.set(Self::UNTRACED, untraced);
    }

    /// Whether the trace sink shows nothing for this activation: it runs a
    /// line typed at a debug pause or was called from one.
    #[inline(always)]
    pub(crate) fn silenced(self) -> bool {
        self.0 & (Self::DEBUG_PAUSE | Self::UNTRACED) != 0
    }

    /// Whether an embedding started this program as a subroutine or a
    /// function, through `RexxStart`, rather than a call in Rexx code.
    pub(crate) fn embedding_start(self) -> bool {
        self.0 & Self::EMBEDDING_START != 0
    }

    pub(crate) fn set_embedding_start(&mut self, started: bool) {
        self.set(Self::EMBEDDING_START, started);
    }

    fn set(&mut self, bit: u8, on: bool) {
        if on {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }
}

/// Run-time name bindings. An internal call shares the caller's table until
/// it binds a new name. Empty tables need no allocation.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub(crate) struct ExtraNames(Option<Rc<KeyedNameMap<Box<[u8]>, usize>>>);

impl ExtraNames {
    pub(crate) fn get(&self, name: &[u8]) -> Option<usize> {
        self.0.as_deref()?.get(name).copied()
    }

    /// Binds `name` to `slot`. The table hashes with `seed`, the
    /// interpreter's, because a program chooses these names at run time.
    pub(crate) fn insert(&mut self, seed: HashSeed, name: Box<[u8]>, slot: usize) {
        let names = self
            .0
            .get_or_insert_with(|| Rc::new(KeyedNameMap::with_hasher(KeyedHasher::of(seed))));
        Rc::make_mut(names).insert(name, slot);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&Box<[u8]>, &usize)> {
        self.0.iter().flat_map(|names| names.iter())
    }
}

/// The part of an activation most never use, boxed off the call path.
#[derive(Default)]
pub(crate) struct ActivationCold {
    /// The condition `CONDITION()` reports in this activation, or `None`
    /// when no handler has been entered here. [`TrappedCondition`] carries
    /// the measurements for the copy-on-call, never-write-back rule it
    /// follows along with [`Activation::traps`].
    pub(crate) condition: Option<TrappedCondition>,
    /// The condition `RAISE PROPAGATE` re-raises here.
    pub(crate) active_condition: Option<Rc<crate::ActiveCondition>>,
    /// `RANDOM`'s state for a top-level activation, `None` before its first
    /// draw.
    pub(crate) random_seed: Option<u64>,
    /// What each outstanding `SETLOCAL` saved, innermost last: the directory
    /// and the whole environment.
    pub(crate) locals: Vec<(std::path::PathBuf, Vec<(Vec<u8>, Vec<u8>)>)>,
    /// Where a name this activation meets for the first time binds after a
    /// method's `USE LOCAL`, or `None` without one.
    pub(crate) auto_expose: Option<AutoExpose>,
    /// The `Method` or `Routine` object this activation runs for, kept here
    /// because no dictionary entry need name it: the one `Object~run`, a
    /// `Directory` entry or `Routine~call` ran, or the first
    /// `.context~executable` answered.
    pub(crate) executable: Option<ObjRef>,
    /// The directive whose clause this level is stopped on, for a level that
    /// runs no body: a `::CONSTANT` expression's, and the package level
    /// installing it.
    pub(crate) directive_clause: Option<usize>,
    /// The security manager this activation runs under, kept once its
    /// package's was replaced after the activation began: an activation keeps
    /// the manager its package had when it started, and an internal call its
    /// caller's.
    pub(crate) security_manager: Option<Option<ObjRef>>,
    /// This activation's `CALL ON` trap delayed while the handler it called
    /// runs.
    pub(crate) delayed: Option<crate::DelayedTrap>,
    /// The clause inside a block where this activation's run last landed
    /// out of order: the label a `SIGNAL` transferred to, or the label a
    /// `CALL` started the activation at. Every block around it was closed by
    /// the landing, so the clause that closes each one raises when the run
    /// reaches it (`r[instr.signal.ends]`). `None` when the run last landed
    /// outside every block, or never did.
    pub(crate) landed_at: Option<usize>,
    /// Whether a `RETURN` in an `INTERPRET` fragment, or a `RAISE`'s `EXIT`
    /// that left a fragment or an internal call, ended this activation. That
    /// leaves it stopped on the `INTERPRET` or calling clause at that clause's
    /// indent, where a body's own `RETURN`, and an `EXIT` instruction
    /// anywhere, has closed its blocks.
    pub(crate) ended_in_fragment: bool,
    /// Whether the `EXIT` now ending this activation came from a `RAISE`
    /// rather than from an `EXIT` instruction: a `RAISE` run here, or one that
    /// ended an internal call made from here.
    pub(crate) exit_raised: bool,
    /// Whether this activation's body ended by running off its end, rather
    /// than at an `EXIT`, a `RETURN` or an error.
    pub(crate) ran_off: bool,
}

/// A `USE LOCAL` method's object pool and the names it keeps local.
#[derive(Clone)]
pub(crate) struct AutoExpose {
    pub(crate) owner: ObjRef,
    pub(crate) scope: ObjRef,
    /// The listed names and `SELF`, `SUPER`, `RC`, `SIGL` and `RESULT`.
    pub(crate) local: Rc<[Box<[u8]>]>,
}

impl ActivationCold {
    /// What an internal call or `CALL ON` handler starts from: the caller's
    /// two conditions, its `USE LOCAL` pool and its kept security manager,
    /// and neither its seed nor its `SETLOCAL` list, which stay on the
    /// top-level activation.
    pub(crate) fn inherited(&self) -> Option<Box<ActivationCold>> {
        if self.condition.is_none()
            && self.active_condition.is_none()
            && self.auto_expose.is_none()
            && self.security_manager.is_none()
        {
            return None;
        }
        Some(Box::new(ActivationCold {
            condition: self.condition.clone(),
            active_condition: self.active_condition.clone(),
            auto_expose: self.auto_expose.clone(),
            security_manager: self.security_manager,
            ..ActivationCold::default()
        }))
    }
}

/// What a `REPLY` leaves its activation until the activation ends.
pub(crate) struct Replied {
    /// What the caller resumes with.
    pub(crate) value: Option<ObjRef>,
    /// The activity the rest of the body moved to, once the split ran.
    pub(crate) continuation: Option<Box<crate::scheduler::Idle>>,
    /// The activity the rest of the body is to move to, made by the `REPLY`
    /// itself so that one that cannot be had is that clause's condition
    /// (`r[instr.reply.memory]`), until the split takes it.
    pub(crate) prepared: Option<Box<crate::scheduler::Idle>>,
}

impl Replied {
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        out.extend(self.value);
        if let Some(continuation) = &self.continuation {
            continuation.object_roots(out);
        }
    }
}

/// One variable an `EXPOSE` bound: which object's pools hold it, which of that
/// object's pools, and under what name.
#[derive(Clone, Debug)]
pub(crate) struct InstanceVar {
    /// The object whose [`correxxt_core::ScopePools`] hold this variable.
    pub(crate) owner: ObjRef,
    /// Which of the owner's pools -- the running method's declaring class.
    pub(crate) scope: ObjRef,
    /// The name the pool is keyed on, upcased as every variable name here is.
    /// Shared: an `EXPOSE` of a symbol binds the one its plan holds
    /// ([`crate::plan::Plan::exposed_name`]).
    pub(crate) name: Rc<[u8]>,
}

/// An activation's exposures ([`Activation::exposed`]): each slot an `EXPOSE`
/// bound and the variable it bound it to, with a bit set in `mask` for each
/// such slot below 64, so that a read of an ordinary local in a method that
/// exposes something skips the list.
#[derive(Clone, Debug, Default)]
pub(crate) struct Exposures {
    list: Vec<(usize, InstanceVar)>,
    /// Bit `s` set exactly where `list` names slot `s`, for `s` below 64.
    mask: u64,
}

impl Exposures {
    /// `list` with its mask.
    pub(crate) fn from_list(list: Vec<(usize, InstanceVar)>) -> Exposures {
        let mask = list
            .iter()
            .filter(|(slot, _)| *slot < 64)
            .fold(0, |mask, (slot, _)| mask | (1 << slot));
        Exposures { list, mask }
    }

    /// The variable slot `slot` is bound to.
    #[inline]
    pub(crate) fn find(&self, slot: usize) -> Option<&InstanceVar> {
        if slot < 64 && self.mask & (1 << slot) == 0 {
            return None;
        }
        self.list
            .iter()
            .find(|(at, _)| *at == slot)
            .map(|(_, var)| var)
    }

    /// Binds `slot` to `var`. Replaced rather than appended: `expose v v` is
    /// legal, and two entries for one slot would leave every later read
    /// deciding between them by list order.
    pub(crate) fn bind(&mut self, slot: usize, var: InstanceVar) {
        match self.list.iter_mut().find(|(at, _)| *at == slot) {
            Some(bound) => bound.1 = var,
            None => {
                self.list.push((slot, var));
                if slot < 64 {
                    self.mask |= 1 << slot;
                }
            }
        }
    }

    /// Every binding, in the order the slots were first bound.
    pub(crate) fn iter(&self) -> std::slice::Iter<'_, (usize, InstanceVar)> {
        self.list.iter()
    }

    /// Unbinds every slot, keeping the list's capacity.
    pub(crate) fn clear(&mut self) {
        self.list.clear();
        self.mask = 0;
    }
}

impl Activation {
    /// A fresh top-level activation: no run-time bindings yet, default
    /// `NUMERIC` settings, `TRACE` off. What `Interp::run` starts every
    /// program with.
    pub(crate) fn new(
        id: ActivationId,
        program: Rc<LoadedProgram>,
        program_id: ProgramId,
        plan: Rc<Plan>,
        frame: SlotFrame,
    ) -> Activation {
        Activation {
            id,
            program,
            program_id,
            body: None,
            plan,
            rs: None,
            extra: ExtraNames::default(),
            frame,
            owns_frame: true,
            entry: Entry::TopLevel,
            // The word `rexx p.rex` puts here: the front end starts a program
            // as `RXCOMMAND`, whose string is `COMMAND`.
            call_type: CallType::Command,
            method_identity: None,
            exposed: None,
            reply: ReplyState::None,
            replied_a_value: false,
            replied: None,
            flags: ActivationFlags::default(),
            first_instruction_pending: true,
            trace_entry: TraceEntry::Pending,
            settled: false,
            pc: 0,
            settings: Settings::default(),
            condition_syntax: ConditionSyntax::default(),
            // `NORMAL` and not `OFF`: the two behave identically here and a
            // program can tell them apart, measured -- `say trace()` as the
            // first clause of a program with no `TRACE` instruction prints
            // `N`.
            trace_mode: TraceMode::NORMAL,
            debug: DebugState::default(),
            address: AddressState::default(),
            io_configs: None,
            traps: TrapMap::default(),
            cold: None,
            clock: ClauseClock::default(),
            context_object: None,
            notify_message: None,
            clause: ClauseSnapshot::default(),
            invocation: None,
            call_name: None,
            call_arguments: None,
            streams: None,
        }
    }

    /// The activation a `CALL` pushes: it starts at `pc`, and it **inherits
    /// every field [`Activation::reset_nested`] takes** from the caller rather
    /// than defaulting them.
    /// ```text
    /// numeric digits 7 / fuzz 2 / form engineering    routine: 9 0 SCIENTIFIC
    /// address system                                  routine: address() = sh
    /// signal on syntax name mytrap, routine has its   the routine's own mytrap
    ///   own mytrap: label and raises 1/0              never runs; the caller's does
    /// inside a SIGNAL ON SYNTAX handler, condition()  routine: the null string
    /// trace r in the caller                           routine: trace() = N,
    ///                                                 none of its clauses echoed
    /// ```
    pub(crate) fn nested(id: ActivationId, caller: &Activation, pc: usize) -> Activation {
        let mut callee = Activation::routine(
            id,
            Rc::clone(&caller.program),
            caller.program_id,
            0,
            Rc::clone(&caller.plan),
            caller.frame,
            caller.call_type,
        );
        callee.reset_nested(id, caller, pc);
        callee
    }

    /// [`Activation::nested`] written over a recycled activation, field by
    /// field, for the reasons [`Activation::reset_method`] gives.
    #[inline]
    pub(crate) fn reset_nested(&mut self, id: ActivationId, caller: &Activation, pc: usize) {
        let Activation {
            id: id_field,
            program,
            program_id,
            body,
            plan,
            extra,
            frame,
            owns_frame,
            entry,
            rs,
            call_type,
            method_identity,
            exposed,
            reply,
            replied_a_value,
            replied,
            flags,
            first_instruction_pending,
            trace_entry,
            settled,
            pc: pc_field,
            settings,
            condition_syntax,
            trace_mode,
            debug,
            address,
            io_configs,
            traps,
            cold,
            clock,
            context_object,
            notify_message,
            clause,
            invocation,
            call_name,
            call_arguments,
            streams,
        } = self;
        *id_field = id;
        // The caller's own program and body selector, which a label
        // callee inherits: the same pair `resolve_call` searched.
        program.clone_from(&caller.program);
        *program_id = caller.program_id;
        *body = caller.body;
        plan.clone_from(&caller.plan);
        extra.clone_from(&caller.extra);
        *frame = caller.frame;
        *owns_frame = false;
        *entry = Entry::InternalCall;
        *rs = caller.rs;
        // An internal label answers `PARSE SOURCE`'s second word from the
        // activation it was called out of, whichever form called it.
        // Measured, a `::routine` invoked as a function whose body
        // `CALL`s a label reads `FUNCTION` inside that label, not
        // `SUBROUTINE`.
        *call_type = caller.call_type;
        *method_identity = None;
        // Cloned with `extra`, and for the same reason: a label
        // reached without `PROCEDURE` shares the caller's pool, and an
        // exposed name is part of that pool. Measured -- a class
        // method exposing `v`, calling a label that assigns `v`, and a
        // second class method reading `v` back -- the assignment
        // reaches the object variable. Without this the label writes
        // the frame slot the exposure left empty and the write is
        // lost.
        exposed.clone_from(&caller.exposed);
        *reply = ReplyState::None;
        *replied_a_value = false;
        *replied = None;
        *flags = ActivationFlags::default();
        *first_instruction_pending = true;
        *trace_entry = TraceEntry::Pending;
        *settled = false;
        *pc_field = pc;
        settings.clone_from(&caller.settings);
        // Inherited with `settings` and for its reason: a `SIGNAL ON`
        // in the caller turned the package's escalation off for the
        // rest of that activation, and an internal call is still
        // inside it.
        *condition_syntax = caller.condition_syntax;
        *trace_mode = caller.trace_mode;
        // The pauses still to skip included.
        *debug = caller.debug;
        // Both halves of the pair, not just the current one:
        // measured, a callee's own bare `ADDRESS` swaps to the
        // *caller's* alternate. `Activation::address`' own doc
        // comment has the transcript.
        address.clone_from(&caller.address);
        // The refcount, not the table: a write in the callee
        // clones first, which is how the inheritance stays
        // one-way.
        io_configs.clone_from(&caller.io_configs);
        // Cloned in and never written back, exactly like `settings`
        // and `trace_mode` beside it -- `Activation::traps`' own doc
        // comment has the three probes that measure the inheritance
        // and its one-way direction.
        traps.clone_from(&caller.traps);
        // Same one-way rule again: an internal call sees the caller's
        // `CONDITION()` answers and a reset inside the callee dies
        // with it. `TrappedCondition`'s own doc comment has the
        // four-line transcript. `RAISE PROPAGATE`'s condition and the
        // elapsed clock are copied the same way.
        *cold = caller.cold.as_deref().and_then(ActivationCold::inherited);
        *clock = caller.clock.for_label();
        *context_object = None;
        *notify_message = None;
        *clause = ClauseSnapshot::default();
        *invocation = None;
        *call_name = None;
        *call_arguments = None;
        *streams = None;
    }

    /// The activation a call into a `::ROUTINE` directive pushes: it starts
    /// at instruction 0 of `directives[body]`'s own body, in a pool of its
    /// own, and it inherits **nothing**.
    pub(crate) fn routine(
        id: ActivationId,
        program: Rc<LoadedProgram>,
        program_id: ProgramId,
        body: usize,
        plan: Rc<Plan>,
        frame: SlotFrame,
        call_type: CallType,
    ) -> Activation {
        Activation {
            id,
            program,
            program_id,
            body: Some(body),
            plan,
            extra: ExtraNames::default(),
            frame,
            owns_frame: true,
            entry: Entry::Routine,
            // Not inherited: measured, a `::ROUTINE` called after a failing
            // command answers `.RS` as its own name, where an internal label
            // called from the same place answers 1.
            rs: None,
            call_type,
            method_identity: None,
            exposed: None,
            reply: ReplyState::None,
            replied_a_value: false,
            replied: None,
            flags: ActivationFlags::default(),
            first_instruction_pending: true,
            trace_entry: TraceEntry::Pending,
            settled: false,
            pc: 0,
            settings: Settings::default(),
            condition_syntax: ConditionSyntax::default(),
            trace_mode: TraceMode::NORMAL,
            debug: DebugState::default(),
            address: AddressState::default(),
            io_configs: None,
            traps: TrapMap::default(),
            cold: None,
            clock: ClauseClock::default(),
            context_object: None,
            notify_message: None,
            clause: ClauseSnapshot::default(),
            invocation: None,
            call_name: None,
            call_arguments: None,
            streams: None,
        }
    }

    /// The activation a message send into a `::METHOD` body pushes. Built
    /// in place in the send path: measured, out of line it costs `sendloop`
    /// 11 instructions a send.
    #[inline(always)]
    pub(crate) fn method(
        id: ActivationId,
        program: Rc<LoadedProgram>,
        program_id: ProgramId,
        body: usize,
        plan: Rc<Plan>,
        frame: SlotFrame,
        identity: MethodIdentity,
    ) -> Activation {
        Activation {
            id,
            program,
            program_id,
            body: Some(body),
            plan,
            extra: ExtraNames::default(),
            frame,
            owns_frame: true,
            entry: Entry::Method,
            rs: None,
            call_type: CallType::Method,
            method_identity: Some(identity),
            exposed: None,
            reply: ReplyState::None,
            replied_a_value: false,
            replied: None,
            flags: ActivationFlags::default(),
            first_instruction_pending: true,
            trace_entry: TraceEntry::Pending,
            settled: false,
            pc: 0,
            settings: Settings::default(),
            condition_syntax: ConditionSyntax::default(),
            trace_mode: TraceMode::NORMAL,
            debug: DebugState::default(),
            address: AddressState::default(),
            io_configs: None,
            traps: TrapMap::default(),
            cold: None,
            clock: ClauseClock::default(),
            context_object: None,
            notify_message: None,
            clause: ClauseSnapshot::default(),
            invocation: None,
            call_name: None,
            call_arguments: None,
            streams: None,
        }
    }

    /// [`Activation::method`] written over a recycled activation, field by
    /// field, so the send path never moves a whole activation: a move is a
    /// copy of a struct just written, and its wide loads stall on the
    /// narrower stores that built it. The destructuring names every field,
    /// so a field added to [`Activation`] does not compile here until it is
    /// given its method value.
    #[inline(always)]
    #[expect(
        clippy::too_many_arguments,
        reason = "Activation::method's own arguments, written over the activation"
    )]
    pub(crate) fn reset_method(
        &mut self,
        id: ActivationId,
        program: Rc<LoadedProgram>,
        program_id: ProgramId,
        body: usize,
        plan: Rc<Plan>,
        frame: SlotFrame,
        identity: MethodIdentity,
    ) {
        let Activation {
            id: id_field,
            program: program_field,
            program_id: program_id_field,
            body: body_field,
            plan: plan_field,
            extra,
            frame: frame_field,
            owns_frame,
            entry,
            rs,
            call_type,
            method_identity,
            exposed,
            reply,
            replied_a_value,
            replied,
            flags,
            first_instruction_pending,
            trace_entry,
            settled,
            pc,
            settings,
            condition_syntax,
            trace_mode,
            debug,
            address,
            io_configs,
            traps,
            cold,
            clock,
            context_object,
            notify_message,
            clause,
            invocation,
            call_name,
            call_arguments,
            streams,
        } = self;
        *id_field = id;
        *program_field = program;
        *program_id_field = program_id;
        *body_field = Some(body);
        *plan_field = plan;
        *extra = ExtraNames::default();
        *frame_field = frame;
        *owns_frame = true;
        *entry = Entry::Method;
        *rs = None;
        *call_type = CallType::Method;
        *method_identity = Some(identity);
        *exposed = None;
        *reply = ReplyState::None;
        *replied_a_value = false;
        *replied = None;
        *flags = ActivationFlags::default();
        *first_instruction_pending = true;
        *trace_entry = TraceEntry::Pending;
        *settled = false;
        *pc = 0;
        *settings = Settings::default();
        *condition_syntax = ConditionSyntax::default();
        *trace_mode = TraceMode::NORMAL;
        *debug = DebugState::default();
        *address = AddressState::default();
        *io_configs = None;
        *traps = TrapMap::default();
        *cold = None;
        *clock = ClauseClock::default();
        *context_object = None;
        *notify_message = None;
        *clause = ClauseSnapshot::default();
        *invocation = None;
        *call_name = None;
        *call_arguments = None;
        *streams = None;
    }

    /// The key this activation's body is cached under, in both the plan
    /// cache and the chunk cache.
    pub(crate) fn body_key(&self) -> BodyKey {
        BodyKey {
            program: self.program_id,
            directive: self.body,
        }
    }

    /// The name this activation was invoked under, empty for one that has
    /// not started running -- see [`Activation::call_name`].
    pub(crate) fn invoked_as(&self) -> &[u8] {
        if let Some(identity) = &self.method_identity {
            return &identity.name;
        }
        self.call_name.as_deref().unwrap_or_default()
    }

    /// The arguments this activation was entered with, the other half of
    /// [`Activation::invoked_as`].
    pub(crate) fn invoked_with(&self) -> &[Option<ObjRef>] {
        self.call_arguments.as_deref().unwrap_or_default()
    }

    /// The condition `CONDITION()` reports here.
    pub(crate) fn condition(&self) -> Option<&TrappedCondition> {
        self.cold.as_deref()?.condition.as_ref()
    }

    /// Replaces [`Activation::condition`], answering the one it held.
    pub(crate) fn replace_condition(
        &mut self,
        condition: Option<TrappedCondition>,
    ) -> Option<TrappedCondition> {
        if condition.is_none() && self.cold.is_none() {
            return None;
        }
        std::mem::replace(&mut self.cold_mut().condition, condition)
    }

    /// The cold part, allocated on the first ask.
    pub(crate) fn cold_mut(&mut self) -> &mut ActivationCold {
        #[cfg(test)]
        if self.cold.is_none() {
            crate::ir::drive::count_cold_part();
        }
        self.cold.get_or_insert_with(Box::default)
    }

    /// Records that this activation's run lands on the clause at `target`
    /// out of order, as [`ActivationCold::landed_at`] says. A landing outside
    /// every block, which a label at the static indent of the body's top is,
    /// allocates nothing.
    pub(crate) fn land_at(&mut self, target: usize) {
        let in_block = self
            .plan
            .indents
            .get(target)
            .is_none_or(|&indent| indent > 0);
        if in_block {
            self.cold_mut().landed_at = Some(target);
            self.settled = false;
        } else if let Some(cold) = self.cold.as_deref_mut() {
            cold.landed_at = None;
        }
    }

    /// Where [`Activation::land_at`] last recorded a landing inside a block.
    #[inline(always)]
    pub(crate) fn landed_at(&self) -> Option<usize> {
        self.cold.as_deref().and_then(|cold| cold.landed_at)
    }

    /// How far this activation is past the point where a `>I>` could still be
    /// announced.
    #[inline(always)]
    pub(crate) fn trace_entry(&self) -> TraceEntry {
        self.trace_entry
    }

    /// Sets what [`Activation::trace_entry`] answers.
    pub(crate) fn set_trace_entry(&mut self, entry: TraceEntry) {
        self.trace_entry = entry;
        self.settled = false;
    }

    /// Whether a clause's opening has nothing to do for this activation beyond
    /// its ordinary writes.
    #[inline(always)]
    pub(crate) fn is_settled(&self) -> bool {
        debug_assert!(
            !self.settled || (!self.trace_entry.steps() && self.landed_at().is_none()),
            "a settled activation whose trace entry steps, or that has a landing on record"
        );
        self.settled
    }

    /// Steps the trace entry for a clause that opens, answers where a run
    /// landed inside a block, and notes whether the next opening has either to
    /// do.
    pub(crate) fn settle(&mut self) -> Option<usize> {
        self.trace_entry = self.trace_entry.stepped();
        let landed = self.landed_at();
        self.settled = landed.is_none() && !self.trace_entry.steps();
        landed
    }

    /// Appends every `ObjRef` this activation holds to `out`.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        let Activation {
            id: _,
            program: _,
            program_id: _,
            body: _,
            plan: _,
            extra: _,
            frame: _,
            owns_frame: _,
            entry: _,
            call_type: _,
            rs: _,
            method_identity,
            exposed,
            reply: _,
            replied_a_value: _,
            replied,
            flags: _,
            first_instruction_pending: _,
            trace_entry: _,
            settled: _,
            pc: _,
            settings: _,
            condition_syntax: _,
            trace_mode: _,
            address: _,
            // Parse data behind an `Rc`: an `AddressIo` holds expressions and
            // symbol ids, never an `ObjRef`. What a redirection *evaluates*
            // to is a temp of the command that built it.
            io_configs: _,
            // Plain bookkeeping: counters and flags, no `ObjRef` among them.
            debug: _,
            traps: _,
            cold,
            clock: _,
            context_object,
            notify_message,
            clause: _,
            invocation: _,
            call_name: _,
            call_arguments,
            streams,
        } = self;
        out.extend(*context_object);
        out.extend(*notify_message);
        if let Some(replied) = replied {
            replied.object_roots(out);
        }
        // The cold part and the trapped condition's own object, destructured
        // rather than reached through a field: the exhaustive match above
        // guards this struct's fields, and an `ObjRef` added to
        // `ActivationCold`, `TrappedCondition` or `AutoExpose` would otherwise
        // arrive unrooted with nothing to say so.
        if let Some(ActivationCold {
            condition,
            // A `Raised` and its failure sites: bytes and numbers.
            active_condition: _,
            random_seed: _,
            // Paths and environment bytes.
            locals: _,
            auto_expose,
            executable,
            // A directive index.
            directive_clause: _,
            security_manager,
            delayed,
            // A clause index.
            landed_at: _,
            // Flags.
            ended_in_fragment: _,
            exit_raised: _,
            ran_off: _,
        }) = cold.as_deref()
        {
            if let Some(TrappedCondition {
                name: _,
                call: _,
                description: _,
                object,
            }) = condition
            {
                out.extend(*object);
            }
            if let Some(AutoExpose {
                owner,
                scope,
                local: _,
            }) = auto_expose
            {
                out.extend([*owner, *scope]);
            }
            out.extend(*executable);
            out.extend(security_manager.flatten());
            if let Some(delayed) = delayed {
                out.extend(delayed.held.iter().filter_map(|pending| pending.object));
            }
        }
        // The table's streams. An activation is a root, and a stream only
        // the table holds is reachable through nothing else.
        if let Some(table) = streams {
            out.extend(table.values().map(|entry| entry.object()));
        }
        // The convention's own values, which a moved `REPLY` continuation
        // also roots from its `CallContext`: this activation holds a
        // refcount clone of the same slice.
        out.extend(
            call_arguments
                .iter()
                .flat_map(|args| args.iter().flatten().copied()),
        );
        if let Some(MethodIdentity {
            name: _,
            scope,
            receiver,
        }) = method_identity
        {
            out.push(*scope);
            out.push(*receiver);
        }
        for (
            _,
            InstanceVar {
                owner,
                scope,
                name: _,
            },
        ) in exposed.iter().flat_map(|exposed| exposed.iter())
        {
            out.push(*owner);
            out.push(*scope);
        }
    }
}

/// The code body a `(program, selector)` pair denotes: `None` is
/// `program.main`, `Some(i)` is `program.directives[i]`'s own body.
pub(crate) fn body_of(program: &Program, selector: Option<usize>) -> Option<&CodeBody> {
    match selector {
        None => Some(&program.main),
        Some(index) => match &program.directives.get(index)?.kind {
            DirectiveKind::Routine(routine) => routine.body.as_deref(),
            DirectiveKind::Method(method) => method.body.as_deref(),
            DirectiveKind::Attribute(attribute) => attribute.body.as_deref(),
            _ => None,
        },
    }
}

impl Interp {
    /// Mints the next [`ActivationId`]. Every `Activation` this crate pushes
    /// gets its identity from here and nowhere else, which is what makes
    /// "unique for the life of the `Interp`" a property of the code rather
    /// than a convention.
    pub(crate) fn next_activation_id(&mut self) -> ActivationId {
        let id = ActivationId(self.next_activation_id);
        self.next_activation_id += 1;
        id
    }

    /// The activation stack innermost first -- the order it is walked in and
    /// the order `RexxContext~stackFrames` answers in.
    pub(crate) fn frames(&self) -> impl DoubleEndedIterator<Item = &Activation> {
        self.activity
            .running
            .iter()
            .map(std::ops::Deref::deref)
            .chain(self.activity.suspended.iter().rev().map(Box::as_ref))
    }

    /// The depth [`Interp::frames`] lists the activation `id` at, where the
    /// activity runs it.
    pub(crate) fn depth_of(&self, id: ActivationId) -> Option<usize> {
        let running = self.activity.running.as_deref();
        if running.is_some_and(|running| running.id == id) {
            return Some(0);
        }
        let suspended = &self.activity.suspended;
        let row = suspended
            .binary_search_by_key(&id, |activation| activation.id)
            .ok()?;
        Some(suspended.len() - 1 - row + usize::from(running.is_some()))
    }

    /// The stream table of the activation that owns one: the innermost
    /// method, else the outermost program, which in an embedding instance is
    /// whatever the host ran (a program, a routine or a package's prologue)
    /// on the instance's root. Internal calls, `PROCEDURE`
    /// routines, `::ROUTINE`s, `INTERPRET` and a program run by `CALL`, by a
    /// function call or by `::REQUIRES` all borrow their caller's, which is
    /// measured -- a routine or a called program advances the caller's read
    /// position, and a stream it leaves open stays open in the caller, where
    /// a method call does neither (#1615).
    pub(crate) fn stream_table(&self) -> Option<&StreamTable> {
        let owner = self.stream_owner()?;
        self.frames()
            .nth(owner)
            .and_then(|frame| frame.streams.as_deref())
    }

    /// Where the activation that owns the stream table is among
    /// [`Interp::frames`], innermost first: the innermost method, else the
    /// outermost program. The instance root an embedding's host calls run on
    /// stands for ooRexx's native base, which owns no table, so the lowest
    /// activation above it owns one instead: each `CallProgram`,
    /// `CallRoutine` or `LoadPackage` of the host starts with a table of its
    /// own, as in ooRexx, where two `CallProgram`s in a row each read a file
    /// from its start.
    fn stream_owner(&self) -> Option<usize> {
        let mut program = None;
        let mut lowest = None;
        for (at, frame) in self.frames().enumerate() {
            if self.is_instance_root(frame.program_id) {
                return lowest;
            }
            lowest = Some(at);
            match frame.entry {
                Entry::Method => return Some(at),
                Entry::TopLevel => program = Some(at),
                Entry::InternalCall | Entry::Routine => {}
            }
        }
        program
    }

    /// Whether every activation from depth `from` of [`Interp::frames`] out
    /// is the instance's root, or there is none: the activation at `from`
    /// minus one has nothing of the program below it.
    pub(crate) fn nothing_below(&self, from: usize) -> bool {
        self.frames()
            .skip(from)
            .all(|frame| self.is_instance_root(frame.program_id))
    }

    /// The program of the running activation, where that is Rexx code: `None`
    /// also where the instance's root is all that runs.
    pub(crate) fn running_code(&self) -> Option<crate::ProgramId> {
        self.running_program()
            .filter(|&program| !self.is_instance_root(program))
    }

    /// Gives the running activation, which has nothing below it, the stream
    /// table that an install's level or a `::REQUIRES` prologue so placed
    /// left as it ended ([`Activity::outer_streams`]).
    ///
    /// [`Activity::outer_streams`]: crate::activity::Activity::outer_streams
    pub(crate) fn take_outer_streams(&mut self) {
        if let Some(left) = self.activity.outer_streams.take() {
            self.activation_mut().streams = Some(left);
        }
    }

    /// Keeps the stream table of `ended`, an activation that had nothing
    /// below it, for the next one so placed to take
    /// ([`Interp::take_outer_streams`]).
    pub(crate) fn leave_outer_streams(&mut self, ended: &mut Activation) {
        self.activity.outer_streams = ended.streams.take();
    }

    /// The owning frame's optional table for a caller that inserts or removes,
    /// the one [`Interp::stream_table`] reads.
    pub(crate) fn stream_table_mut(&mut self) -> Option<&mut Option<Box<StreamTable>>> {
        let owner = self.stream_owner()?;
        let running = usize::from(self.activity.running.is_some());
        if owner < running {
            return self
                .activity
                .running
                .as_deref_mut()
                .map(|frame| &mut frame.streams);
        }
        let below = owner - running;
        let suspended = &mut self.activity.suspended;
        let at = suspended.len().checked_sub(below + 1)?;
        suspended.get_mut(at).map(|frame| &mut frame.streams)
    }

    /// The innermost activation that is not an internal call: the one
    /// `RANDOM`'s seed and `SETLOCAL`'s list belong to (an internal call
    /// delegates to its parent).
    pub(crate) fn top_level_activation_mut(&mut self) -> Option<&mut Activation> {
        if self
            .activity
            .running
            .as_deref()
            .is_some_and(|frame| frame.entry != Entry::InternalCall)
        {
            return self.activity.running.as_deref_mut();
        }
        self.activity
            .suspended
            .iter_mut()
            .rev()
            .map(Box::as_mut)
            .find(|frame| frame.entry != Entry::InternalCall)
    }

    /// The activation at `depth`, counted as [`Activity::frames`] counts: `0`
    /// is the running one.
    ///
    /// [`Activity::frames`]: crate::activity::Activity::frames
    pub(crate) fn frame_at(&self, depth: usize) -> Option<&Activation> {
        match self.frame_slot(depth)? {
            FrameSlot::Running => self.activity.running.as_deref(),
            FrameSlot::Suspended(index) => self.activity.suspended.get(index).map(Box::as_ref),
        }
    }

    /// Where the activation at `depth` is kept, or `None` past the deepest.
    /// [`Interp::frame_at`] and [`Interp::frame_at_mut`] both index through
    /// this, so they cannot disagree; `frames` counts the same way
    /// (`frame_slot_counts_as_frames_does`).
    fn frame_slot(&self, depth: usize) -> Option<FrameSlot> {
        match depth.checked_sub(usize::from(self.activity.running.is_some())) {
            None => Some(FrameSlot::Running),
            Some(below) => self
                .activity
                .suspended
                .len()
                .checked_sub(below + 1)
                .map(FrameSlot::Suspended),
        }
    }

    /// Whether `id` is the activation a `CallRoutine` or `CallProgram` call
    /// in progress was made from, which the code that call runs does not
    /// reach as its caller ([`crate::activity::ApiBase`]).
    pub(crate) fn below_api_base(&self, id: ActivationId) -> bool {
        self.activity
            .api_bases
            .last()
            .is_some_and(|base| base.below == Some(id))
    }

    /// Whether a library routine that runs in Rust, with no activation of its
    /// own, has a calling activation: one is running, and it is not the one a
    /// `CallRoutine` or `CallProgram` call in progress was made from. A
    /// routine that has none reaches no caller's variables and runs with the
    /// default settings (`r[native.calls.no-caller]`).
    pub(crate) fn routine_has_caller(&self) -> bool {
        self.running_activation()
            .is_some_and(|caller| !self.below_api_base(caller.id))
    }

    /// The depth of the innermost activation that is not an internal call.
    pub(crate) fn first_non_internal_depth(&self) -> usize {
        self.frames()
            .position(|activation| activation.entry != Entry::InternalCall)
            .unwrap_or(0)
    }

    /// How many of the running `INTERPRET` fragments run in the activations
    /// from the running one out to the one at `depth`.
    pub(crate) fn fragments_within(&self, depth: usize) -> usize {
        let levels: Vec<ActivationId> = self.frames().take(depth + 1).map(|a| a.id).collect();
        self.activity
            .fragments
            .iter()
            .rev()
            .take_while(|level| levels.contains(&level.owner))
            .count()
    }

    /// The clause the activation at `depth` is stopped on.
    pub(crate) fn clause_of(&self, depth: usize) -> ClauseSnapshot {
        let (mut snapshot, id) = match self.activity.running.as_deref() {
            Some(running) if depth == 0 => (
                ClauseSnapshot {
                    line: self.activity.clause_state.line(),
                    indent: self.activity.clause_state.current_value_indent,
                    index: self.activity.clause_state.clause_index(),
                },
                running.id,
            ),
            _ => match self.frame_at(depth) {
                Some(activation) => (activation.clause, activation.id),
                None => return ClauseSnapshot::default(),
            },
        };
        // Inside its fragments, the activation is stopped on the outermost
        // one's `INTERPRET` clause, at that clause's indent.
        let fragments = &self.activity.fragments;
        let outermost = fragments.partition_point(|level| level.owner < id);
        if let Some(level) = fragments.get(outermost).filter(|level| level.owner == id) {
            snapshot.indent = level.indent;
        }
        snapshot
    }

    /// [`Interp::frame_at`] for a caller that has to write.
    pub(crate) fn frame_at_mut(&mut self, depth: usize) -> Option<&mut Activation> {
        match self.frame_slot(depth)? {
            FrameSlot::Running => self.activity.running.as_deref_mut(),
            FrameSlot::Suspended(index) => self.activity.suspended.get_mut(index).map(Box::as_mut),
        }
    }

    pub(crate) fn activation(&self) -> &Activation {
        self.activity.running.as_deref().expect("a live activation")
    }

    pub(crate) fn activation_mut(&mut self) -> &mut Activation {
        self.activity
            .running
            .as_deref_mut()
            .expect("a live activation")
    }

    /// The NUMERIC settings in force: the running activation's, or the
    /// defaults on an activity that runs a started message's built-in method,
    /// which has no activation of its own (`r[class.message.start.settings]`).
    #[inline(always)]
    pub(crate) fn numeric_settings(&self) -> &Settings {
        static DEFAULT: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
        match self.activity.running.as_deref() {
            Some(activation) => &activation.settings,
            None => &DEFAULT,
        }
    }

    /// The running activation, or `None` where nothing is running.
    pub(crate) fn running_activation(&self) -> Option<&Activation> {
        self.activity.running.as_deref()
    }

    /// The running activation's own caller, for a writer, or `None` at the
    /// outermost level.
    pub(crate) fn caller_activation_mut(&mut self) -> Option<&mut Activation> {
        self.activity.suspended.last_mut().map(Box::as_mut)
    }

    /// The activation whose trap table answers for a condition raised right
    /// now: the running one, or, while that one is a phantom performing a
    /// non-continuing `FORWARD`'s send, the innermost frame beneath it that
    /// is not.
    pub(crate) fn trap_frame(&self) -> Option<&Activation> {
        let running = self.running_activation()?;
        if !running.flags.forwarded() {
            return Some(running);
        }
        self.activity
            .suspended
            .iter()
            .rev()
            .map(Box::as_ref)
            .find(|activation| !activation.flags.forwarded())
    }

    /// How many activations are live, the running one included.
    pub(crate) fn activation_depth(&self) -> usize {
        self.activity.suspended.len() + usize::from(self.activity.running.is_some())
    }

    /// The depth the nesting limit counts: [`Interp::activation_depth`] and
    /// the running `INTERPRET` texts, on top of the depth of the code whose
    /// trace line the activity delivers.
    pub(crate) fn nesting_depth(&self) -> usize {
        self.activation_depth() + self.activity.fragments.len() + self.activity.depth_base
    }

    /// Makes `activation` the running one and suspends whatever was.
    pub(crate) fn push_activation(&mut self, activation: Activation) {
        let spare = self.spare_activation();
        self.push_activation_in(spare, activation);
    }

    /// [`Interp::push_activation`] in the box `spare`, where there is one.
    pub(crate) fn push_activation_in(
        &mut self,
        spare: Option<Box<Activation>>,
        activation: Activation,
    ) {
        let boxed = match spare {
            Some(mut spare) => {
                *spare = activation;
                spare
            }
            None => Box::new(activation),
        };
        self.push_boxed_activation(boxed);
    }

    /// A box for an activation about to be pushed: a recycled one where the
    /// activity keeps one, for the caller to write over in place.
    #[inline]
    pub(crate) fn spare_activation(&mut self) -> Option<Box<Activation>> {
        self.activity.spare_activations.pop()
    }

    /// [`Interp::push_activation`] of an activation already in its box.
    pub(crate) fn push_boxed_activation(&mut self, boxed: Box<Activation>) {
        // Rexx code starts here, so a primitive level held aside goes on the
        // stack below it ([`Interp::deferred_level`]).
        if self.activity.deferred_level.is_some() {
            self.raise_deferred_level();
        }
        // Code is about to run that could assign a tail variable, so a key a
        // compound read is holding for its clause's write is no longer known
        // to be the key that write would build.
        self.shared_key_for = None;
        // `trace_cache`'s own invariant: the setting travels with whichever
        // activation is running, and this changes which one that is.
        // Debug commands and trace delivery call routines or methods without
        // tracing them (`r[env.debugging.deviation.182]` and
        // `r[class.traceobject.setmakestring]`).
        let mut boxed = boxed;
        if self.silenced() || self.activity.routing_trace {
            boxed.flags.set_untraced(true);
        }
        self.activity.trace_cache =
            crate::trace::TraceCache::of(boxed.trace_mode, boxed.flags.silenced());
        // The clause the activation being suspended is stopped on, which is
        // what its own `StackFrame` reports for as long as it stays
        // suspended: `Activity::clause_state` is about to start describing the
        // callee's clauses instead. Taken here rather than at each of the
        // sites that push, for the reason `Interp::run_activation` takes the
        // calling convention there: this is the one place every push passes.
        let clause = ClauseSnapshot {
            line: self.activity.clause_state.line(),
            indent: self.activity.clause_state.current_value_indent,
            index: self.activity.clause_state.clause_index(),
        };
        debug_assert!(
            (self.activity.running.as_deref()).is_none_or(|outer| outer.id < boxed.id),
            "an activation is made after the one it interrupts"
        );
        if let Some(mut outer) = self.activity.running.replace(boxed) {
            outer.clause = clause;
            self.activity.suspended.push(outer);
        }
    }

    /// Keeps an ended activation's box for the next [`Interp::
    /// push_activation`], instead of returning it to the allocator.
    pub(crate) fn recycle_activation(&mut self, ended: Box<Activation>) {
        if self.activity.spare_activations.len() < SPARE_ACTIVATIONS {
            self.activity.spare_activations.push(ended);
        }
    }

    /// Ends the running activation and resumes its caller, answering the
    /// activation that ended.
    #[inline(always)]
    pub(crate) fn pop_activation(&mut self) -> Option<Box<Activation>> {
        if self
            .activity
            .running
            .as_deref()
            .is_some_and(|ending| ending.cold.is_some())
        {
            self.end_cold();
        }
        let ended = self.activity.running.take()?;
        if !self.activity.issues.is_empty() {
            crate::redirect::drop_ended_issues(&mut self.activity.issues, ended.id);
        }
        self.activity.running = self.activity.suspended.pop();
        // The resumed caller's setting, or `OFF` where nothing is left to
        // resume -- which is the state `Interp::new` starts in.
        self.activity.trace_cache = crate::trace::TraceCache::of(
            self.activity
                .running
                .as_deref()
                .map_or(TraceMode::OFF, |resumed| resumed.trace_mode),
            self.silenced(),
        );
        Some(ended)
    }

    /// An activation ending with `SETLOCAL`s outstanding restores the oldest;
    /// one a `REPLY` moves on ends later, on its continuation's activity.
    #[cold]
    #[inline(never)]
    fn end_cold(&mut self) {
        if !self.activity.pending_traps.is_empty() {
            self.carry_trace_refusals();
        }
        let Some(ending) = self.activity.running.as_deref_mut() else {
            return;
        };
        if let Some(cold) = ending.cold.as_deref_mut()
            && !cold.locals.is_empty()
            && ending
                .replied
                .as_ref()
                .is_none_or(|replied| replied.continuation.is_none())
        {
            let oldest = cold.locals.swap_remove(0);
            cold.locals.clear();
            self.restore_local_environment(oldest);
        }
    }

    /// The `TRACE` setting in force right now: the *running* activation's.
    pub(crate) fn trace_mode(&self) -> TraceMode {
        // **The cache is checked here rather than trusted**, which is what
        // closes the set of places that maintain it: any path that changes
        // the running activation or its setting without going through one of
        // them reddens this at the next clause, in a debug run of anything at
        // all.
        debug_assert_eq!(
            self.running_activation()
                .map(|activation| activation.trace_mode),
            Some(self.activity.trace_cache.mode()),
            "the cached TRACE setting is not the running activation's"
        );
        self.activity.trace_cache.mode()
    }

    /// Sets the running activation's `TRACE`. Only the `TRACE` instruction
    /// and this crate's own tests call it; a callee inherits its starting
    /// value through [`Activation::nested`] instead, never through here.
    pub(crate) fn set_trace_mode(&mut self, mode: TraceMode) {
        let activation = self.activation_mut();
        // r[env.debugging.notice]: interactive tracing turned off ends the
        // period the notice was written for, so the next period writes it
        // again.
        if activation.trace_mode.debug && !mode.debug {
            activation.debug.prompt_issued = false;
        }
        activation.trace_mode = mode;
        self.activity.trace_cache = crate::trace::TraceCache::of(mode, self.silenced());
    }
}

/// One of the condition names the language fixes, used as an index into a
/// [`BuiltinTraps`] slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Builtin {
    Any,
    Error,
    Failure,
    Halt,
    LostDigits,
    NoMethod,
    NoString,
    NotReady,
    NoValue,
    Syntax,
}

impl Builtin {
    const COUNT: usize = 10;

    /// The slot `name` names, or `None` for a name that gets a map entry.
    fn of(name: &[u8]) -> Option<Builtin> {
        Some(match name {
            b"ANY" => Builtin::Any,
            b"ERROR" => Builtin::Error,
            b"FAILURE" => Builtin::Failure,
            b"HALT" => Builtin::Halt,
            b"LOSTDIGITS" => Builtin::LostDigits,
            b"NOMETHOD" => Builtin::NoMethod,
            b"NOSTRING" => Builtin::NoString,
            b"NOTREADY" => Builtin::NotReady,
            b"NOVALUE" => Builtin::NoValue,
            b"SYNTAX" => Builtin::Syntax,
            _ => return None,
        })
    }

    /// The condition's slot in a [`BuiltinTraps`].
    fn slot(self) -> usize {
        match self {
            Builtin::Any => 0,
            Builtin::Error => 1,
            Builtin::Failure => 2,
            Builtin::Halt => 3,
            Builtin::LostDigits => 4,
            Builtin::NoMethod => 5,
            Builtin::NoString => 6,
            Builtin::NotReady => 7,
            Builtin::NoValue => 8,
            Builtin::Syntax => 9,
        }
    }
}

/// A slot per [`Builtin`], allocated only once something is armed.
#[derive(Clone, Default)]
pub(crate) struct BuiltinTraps([Option<Trap>; Builtin::COUNT]);

/// The condition traps armed in one activation.
#[derive(Clone, Default)]
pub(crate) struct TrapMap {
    builtin: Option<Rc<BuiltinTraps>>,
    /// **Boxed, and `None` rather than empty.** A `SIGNAL ON`/`CALL ON` for a
    /// name that is not one of the builtin conditions is rare, and every
    /// activation carried this map whether or not it had one: inline the
    /// `HashMap` is 48 of `TrapMap`'s 56 bytes, and `Interp::push_activation`
    /// copies the whole `Activation` on every call. `TrapMap` is 16 bytes now
    /// and `Activation` 416 rather than 456.
    #[allow(clippy::box_collection)]
    user: Option<Box<FxHashMap<Box<[u8]>, Trap>>>,
}

impl TrapMap {
    pub(crate) fn get(&self, name: &[u8]) -> Option<&Trap> {
        match Builtin::of(name) {
            Some(which) => self.builtin.as_ref()?.0[which.slot()].as_ref(),
            None => self.user.as_ref()?.get(name),
        }
    }

    pub(crate) fn get_mut(&mut self, name: &[u8]) -> Option<&mut Trap> {
        match Builtin::of(name) {
            Some(which) => Rc::make_mut(self.builtin.as_mut()?).0[which.slot()].as_mut(),
            None => self.user.as_mut()?.get_mut(name),
        }
    }

    pub(crate) fn insert(&mut self, name: Box<[u8]>, trap: Trap) {
        match Builtin::of(&name) {
            Some(which) => {
                let slots = self
                    .builtin
                    .get_or_insert_with(|| Rc::new(BuiltinTraps::default()));
                Rc::make_mut(slots).0[which.slot()] = Some(trap);
            }
            None => {
                self.user
                    .get_or_insert_with(Box::default)
                    .insert(name, trap);
            }
        }
    }

    pub(crate) fn remove(&mut self, name: &[u8]) {
        match Builtin::of(name) {
            Some(which) => {
                if let Some(slots) = self.builtin.as_mut() {
                    Rc::make_mut(slots).0[which.slot()] = None;
                }
            }
            None => {
                if let Some(user) = self.user.as_mut() {
                    user.remove(name);
                }
            }
        }
    }

    /// `#[cfg(test)]` because nothing outside the tests asks this: every
    /// caller in the interpreter wants the trap itself, not whether one is
    /// there.
    #[cfg(test)]
    pub(crate) fn contains_key(&self, name: &[u8]) -> bool {
        self.get(name).is_some()
    }
}

/// Where [`Interp::frame_slot`] finds an activation: the running one, or
/// an index into the suspended ones, oldest first.
#[derive(Clone, Copy)]
enum FrameSlot {
    Running,
    Suspended(usize),
}

#[cfg(test)]
mod frame_tests {
    use std::rc::Rc;

    use crate::Interp;
    use crate::loaded::LoadedProgram;
    use crate::plan::BodyKey;

    /// [`Interp::frame_at`] and [`Interp::frame_at_mut`] answer, at every
    /// depth, the activation `frames` reaches at that depth, and nothing past
    /// the deepest: `frames` counts forwards from the running activation, and
    /// the indexing counts backwards into a vector kept oldest first.
    #[test]
    fn frame_slot_counts_as_frames_does() {
        let mut interp = Interp::new();
        let program = Rc::new(LoadedProgram::from(
            correxxt_parse::parse_program(b"nop".to_vec()).expect("a NOP program parses"),
        ));
        let program_id = interp.programs.insert(Rc::clone(&program));
        for live in 1..=4 {
            let plan = interp.plan_for(
                BodyKey {
                    program: program_id,
                    directive: None,
                },
                &program.main,
                &program.symbols,
                &program.source,
            );
            let frame = interp.roots.push_slots(plan.len());
            let id = interp.next_activation_id();
            interp.push_activation(crate::Activation::new(
                id,
                Rc::clone(&program),
                program_id,
                plan,
                frame,
            ));
            let ids: Vec<_> = interp.frames().map(|activation| activation.id).collect();
            assert_eq!(ids.len(), live);
            for (depth, id) in ids.iter().enumerate() {
                assert_eq!(
                    interp.frame_at(depth).map(|a| a.id),
                    Some(*id),
                    "depth {depth}"
                );
                assert_eq!(
                    interp.frame_at_mut(depth).map(|a| a.id),
                    Some(*id),
                    "depth {depth}"
                );
            }
            assert!(interp.frame_at(live).is_none());
            assert!(interp.frame_at_mut(live).is_none());
        }
        // With no activation running, depth 0 is the newest suspended one.
        let running = interp
            .activity
            .running
            .take()
            .expect("a running activation");
        let ids: Vec<_> = interp.frames().map(|activation| activation.id).collect();
        assert_eq!(ids.len(), 3);
        for (depth, id) in ids.iter().enumerate() {
            assert_eq!(
                interp.frame_at(depth).map(|a| a.id),
                Some(*id),
                "depth {depth}"
            );
            assert_eq!(
                interp.frame_at_mut(depth).map(|a| a.id),
                Some(*id),
                "depth {depth}"
            );
        }
        assert!(interp.frame_at(3).is_none());
        assert!(interp.frame_at_mut(3).is_none());
        interp.activity.running = Some(running);
    }
}

#[cfg(test)]
mod extra_names_tests {
    use super::ExtraNames;
    use correxxt_core::HashSeed;

    /// The names a program makes at run time hash with the run's seed, so the
    /// table lists them in an order that differs from seed to seed, where an
    /// unkeyed hash would list them alike for every seed.
    #[test]
    fn the_names_hash_with_the_seed() {
        let order = |seed: u64| {
            let mut names = ExtraNames::default();
            for slot in 0..64usize {
                names.insert(
                    HashSeed::from_u64(seed),
                    format!("V{slot}").into_bytes().into(),
                    slot,
                );
            }
            names.iter().map(|(_, slot)| *slot).collect::<Vec<usize>>()
        };
        assert_eq!(order(1), order(1));
        assert_ne!(order(1), order(2));
    }
}

#[cfg(test)]
mod address_tests {
    use super::AddressState;
    use std::rc::Rc;

    /// **[`AddressState::set_bytes`] leaves what [`AddressState::set`] would**,
    /// which is the whole of its licence to skip the allocation: it is an
    /// optimisation of `set`, not a second rule about what `ADDRESS` does.
    #[test]
    fn set_bytes_agrees_with_set() {
        const NAMES: [&[u8]; 3] = [b"AAA", b"BB", b"C"];
        let mut reached_current = 0;
        let mut reached_alternate = 0;
        for encoded in 0..4usize.pow(6) {
            let mut byte = encoded;
            let (mut fast, mut slow) = (AddressState::default(), AddressState::default());
            for _ in 0..6 {
                let step = byte % 4;
                byte /= 4;
                match step {
                    3 => {
                        fast.toggle();
                        slow.toggle();
                    }
                    name => {
                        let name = NAMES[name];
                        if fast.current.as_deref() == Some(name) {
                            reached_current += 1;
                        } else if fast.alternate.as_deref() == Some(name) {
                            reached_alternate += 1;
                        }
                        fast.set_bytes(name);
                        slow.set(Rc::from(name));
                    }
                }
                assert_eq!(
                    (fast.current.as_deref(), fast.alternate.as_deref()),
                    (slow.current.as_deref(), slow.alternate.as_deref()),
                    "set_bytes and set disagree after sequence {encoded}"
                );
            }
        }
        // **That the situations arise, not that the arms took them.** An arm
        // that tests the wrong half falls through to the allocating path and
        // still answers correctly, so equivalence cannot see it; what this
        // pins is that the sequences above put a name back that is already
        // current, and one that is already the alternate, so the equivalence
        // above is checked over both.
        assert!(
            reached_current > 0 && reached_alternate > 0,
            "the sequences never set a name already held, so the equivalence was not checked \
             over the shapes the shortcuts exist for: current {reached_current}, alternate \
             {reached_alternate}"
        );
    }
}

#[cfg(test)]
mod method_tests {
    use super::{
        Activation, CallType, Entry, InstanceVar, IoConfigs, MethodIdentity, Replied, ReplyState,
        StreamEntry, TraceEntry,
    };
    use crate::Interp;
    use crate::loaded::LoadedProgram;
    use crate::plan::Plan;
    use crate::trace::TraceMode;
    use correxxt_core::ObjRef;
    use correxxt_parse::parse_program;
    use std::rc::Rc;

    /// **[`Activation::reset_method`] leaves what [`Activation::method`]
    /// builds**: the two keep separate copies of a method activation's
    /// starting values (one a struct literal, the other the same values
    /// written field by field over a recycled box), and nothing but this
    /// test ties them together. The recycled activation starts as a
    /// top-level one with every field it could carry over moved off its
    /// default, so a value `reset_method` forgets to write shows up here.
    #[test]
    fn reset_method_writes_what_method_builds() {
        let mut interp = Interp::new();
        let program = Rc::new(LoadedProgram::from(
            parse_program(b"say 1\n::method m\nreturn 2\n".to_vec()).unwrap(),
        ));
        let program_id = interp.programs.insert(Rc::clone(&program));
        let plan = Rc::new(Plan::default());
        let old_frame = interp.roots.push_slots(1);
        let frame = interp.roots.push_slots(2);
        let identity = || MethodIdentity {
            name: Rc::from(&b"M"[..]),
            scope: ObjRef::NIL,
            receiver: ObjRef::NIL,
        };
        let id = interp.next_activation_id();

        let built = Activation::method(
            id,
            Rc::clone(&program),
            program_id,
            0,
            Rc::clone(&plan),
            frame,
            identity(),
        );

        let old_id = interp.next_activation_id();
        let mut reset = Activation::new(
            old_id,
            Rc::clone(&program),
            program_id,
            Rc::new(Plan::default()),
            old_frame,
        );
        dirty(&mut reset);
        reset.reset_method(
            id,
            Rc::clone(&program),
            program_id,
            0,
            Rc::clone(&plan),
            frame,
            identity(),
        );
        assert_same(&built, &reset);
    }

    /// Moves every field of `activation` that a run can change off the
    /// value a fresh one holds.
    fn dirty(activation: &mut Activation) {
        activation.extra.insert(
            correxxt_core::HashSeed::from_u64(1),
            Box::from(&b"X"[..]),
            7,
        );
        activation.owns_frame = false;
        activation.entry = Entry::InternalCall;
        activation.rs = Some(1);
        activation.call_type = CallType::Function;
        activation.method_identity = Some(MethodIdentity {
            name: Rc::from(&b"OLD"[..]),
            scope: ObjRef::NIL,
            receiver: ObjRef::NIL,
        });
        activation.exposed.get_or_insert_default().bind(
            0,
            InstanceVar {
                owner: ObjRef::NIL,
                scope: ObjRef::NIL,
                name: Rc::from(&b"V"[..]),
            },
        );
        activation.reply = ReplyState::Issued;
        activation.replied_a_value = true;
        activation.replied = Some(Box::new(Replied {
            value: None,
            continuation: None,
            prepared: None,
        }));
        activation.flags.set_forwarded(true);
        activation.flags.set_reserved(true);
        activation.first_instruction_pending = false;
        activation.set_trace_entry(TraceEntry::Allowed);
        activation.pc = 5;
        activation.settings.set_digits(5).unwrap();
        activation.trace_mode = TraceMode::RESULTS;
        activation.debug.skip = 3;
        activation.address.set_bytes(b"OTHER");
        activation.io_configs = Some(Rc::new(IoConfigs::default()));
        activation.traps.builtin = Some(Rc::default());
        activation.cold_mut();
        activation.clock.set_moment(1);
        activation.clock.reset();
        activation.context_object = Some(ObjRef::NIL);
        activation.notify_message = Some(ObjRef::NIL);
        activation.clause.line = 9;
        activation.invocation = Some(1);
        activation.call_name = Some(Rc::from(&b"F"[..]));
        activation.call_arguments = Some(Rc::from(Vec::new()));
        activation
            .streams
            .get_or_insert_with(Box::default)
            .insert(Box::from(&b"S"[..]), StreamEntry::Opened(ObjRef::NIL));
    }

    /// Compares `a` and `b` field by field. The destructuring names every
    /// field, so a field added to [`Activation`] does not compile here until
    /// it is compared.
    fn assert_same(a: &Activation, b: &Activation) {
        let Activation {
            id,
            program,
            program_id,
            body,
            plan,
            extra,
            frame,
            owns_frame,
            entry,
            rs,
            call_type,
            method_identity,
            exposed,
            reply,
            replied_a_value,
            replied,
            flags,
            first_instruction_pending,
            trace_entry,
            settled,
            pc,
            settings,
            condition_syntax,
            trace_mode,
            debug,
            address,
            io_configs,
            traps,
            cold,
            clock,
            context_object,
            notify_message,
            clause,
            invocation,
            call_name,
            call_arguments,
            streams,
        } = a;
        assert!(*id == b.id, "id");
        assert!(Rc::ptr_eq(program, &b.program), "program");
        assert!(*program_id == b.program_id, "program_id");
        assert!(*body == b.body, "body");
        assert!(Rc::ptr_eq(plan, &b.plan), "plan");
        assert!(*extra == b.extra, "extra");
        assert!(*frame == b.frame, "frame");
        assert!(*owns_frame == b.owns_frame, "owns_frame");
        assert!(*entry == b.entry, "entry");
        assert!(*rs == b.rs, "rs");
        assert!(*call_type == b.call_type, "call_type");
        let identity = |m: &Option<MethodIdentity>| {
            m.as_ref()
                .map(|m| (Rc::clone(&m.name), m.scope, m.receiver))
        };
        assert!(
            identity(method_identity) == identity(&b.method_identity),
            "method_identity"
        );
        // None rather than an empty list: `Interp::expose_slot` takes the
        // spare list only into an activation that has none.
        assert!(exposed.is_none() && b.exposed.is_none(), "exposed");
        assert!(*reply == b.reply, "reply");
        assert!(*replied_a_value == b.replied_a_value, "replied_a_value");
        assert!(replied.is_none() && b.replied.is_none(), "replied");
        assert!(flags.0 == b.flags.0, "flags");
        assert!(
            *first_instruction_pending == b.first_instruction_pending,
            "first_instruction_pending"
        );
        assert!(*trace_entry == b.trace_entry, "trace_entry");
        assert!(*settled == b.settled, "settled");
        assert!(*pc == b.pc, "pc");
        assert!(*settings == b.settings, "settings");
        assert!(*condition_syntax == b.condition_syntax, "condition_syntax");
        assert!(*trace_mode == b.trace_mode, "trace_mode");
        assert!(*debug == b.debug, "debug");
        assert!(*address == b.address, "address");
        assert!(io_configs.is_none() && b.io_configs.is_none(), "io_configs");
        assert!(
            traps.builtin.is_none()
                && b.traps.builtin.is_none()
                && traps.user.is_none()
                && b.traps.user.is_none(),
            "traps"
        );
        assert!(cold.is_none() && b.cold.is_none(), "cold");
        assert!(*clock == b.clock, "clock");
        assert!(*context_object == b.context_object, "context_object");
        assert!(*notify_message == b.notify_message, "notify_message");
        assert!(
            (clause.line, clause.indent, clause.index)
                == (b.clause.line, b.clause.indent, b.clause.index),
            "clause"
        );
        assert!(*invocation == b.invocation, "invocation");
        assert!(*call_name == b.call_name, "call_name");
        assert!(*call_arguments == b.call_arguments, "call_arguments");
        assert!(*streams == b.streams, "streams");
    }
}
