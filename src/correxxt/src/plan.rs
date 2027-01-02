//! The per-body resolution plan: a name-to-slot table built by one
//! upfront walk over a body's AST at first execution, and cached on
//! `Interp` rather than on the body itself (an `Rc<Program>` gives shared
//! immutable access, so nothing could be written into a `CodeBody` reached
//! through one).

use crate::Interp;
use crate::ir::affinity::ReturnPlan;
use crate::loaded::LoadedProgram;
use crate::run::{NameShape, shape_of};
use crate::trace::{ChunkTrace, TraceEvent};
use correxxt_cast::{CastFrom, CastTruncate};
use correxxt_core::ObjRef;
use correxxt_parse::{
    Call, CallTarget, CodeBody, DirectiveKind, ExprId, Exprs, Fragment, Instruction,
    InstructionKind, Loop, LoopKind, NodeKind, Parse, ParseSource, ProgramSource, Redirection,
    Signal, SymbolId, SymbolTable, Tail, Trace, Use, VariableRef, compound_parts,
};
use std::rc::Rc;
use std::sync::{self, Arc};

/// A loaded program's identity: a slot of [`Programs`] in the low half and
/// the generation it was issued under in the high half. Never reused, so an
/// id whose program was freed misses.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct ProgramId(u64);

impl std::fmt::Display for ProgramId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.slot(), self.generation())
    }
}

impl ProgramId {
    #[inline]
    fn new(slot: u32, generation: u32) -> ProgramId {
        ProgramId(u64::from(generation) << 32 | u64::from(slot))
    }

    /// The slot this id names.
    #[inline]
    fn slot(self) -> u32 {
        u32::cast_truncate(self.0)
    }

    #[inline]
    fn generation(self) -> u32 {
        u32::try_from(self.0 >> 32).expect("the high half")
    }

    /// The id the `slot`th program loaded into a fresh interpreter gets.
    #[cfg(test)]
    pub(crate) fn nth(slot: u32) -> ProgramId {
        ProgramId::new(slot, 0)
    }

    /// The slot this id names.
    #[cfg(test)]
    pub(crate) fn slot_index(self) -> u32 {
        self.slot()
    }
}

/// A package object's hold on its program. The program is freed at the first
/// collection after the last hold is dropped.
#[derive(Clone, Debug)]
pub(crate) struct ProgramHold(#[allow(dead_code)] Arc<ProgramId>);

/// One slot of [`Programs`]: the id it answers to and that id's program.
/// A freed slot holds an id not yet issued.
#[derive(Clone)]
struct ProgramSlot {
    id: ProgramId,
    program: Option<Rc<LoadedProgram>>,
}

/// What stands for one slot's package.
#[derive(Default, Clone)]
struct PackageSlot {
    /// The object standing for the program's package, once built.
    package: Option<ObjRef>,
    /// The holds of every package object over this program, once one is
    /// built. A program no package object was built for is never freed.
    holds: Option<sync::Weak<ProgramId>>,
}

/// Every program the loader has issued an id for, and what stands for each
/// one's package. A freed slot is reused under the next generation.
#[derive(Default, Clone)]
pub(crate) struct Programs {
    slots: Vec<ProgramSlot>,
    packages: Vec<PackageSlot>,
    free: Vec<u32>,
    live: usize,
    /// Every id [`Programs::insert`] issued, in order.
    #[cfg(test)]
    pub(crate) issued: Vec<ProgramId>,
    /// Every id [`Programs::free_unheld`] freed, in order.
    #[cfg(test)]
    pub(crate) freed: Vec<ProgramId>,
}

/// What [`Programs::detached`] copies as it is, and the programs it puts in `Rc`s of its own.
#[cfg(sendable_refs)]
const _: fn(&Programs, &ProgramSlot) = |programs, slot| {
    fn sendable<T: Send>(_: &T) {}
    let Programs {
        // Each a `ProgramSlot`, below.
        slots: _,
        packages,
        free,
        live,
        #[cfg(test)]
            issued: _,
        #[cfg(test)]
            freed: _,
    } = programs;
    sendable(packages);
    sendable(free);
    sendable(live);
    let ProgramSlot { id, program } = slot;
    sendable(id);
    if let Some(program) = program {
        sendable::<LoadedProgram>(program);
    }
};

impl Programs {
    /// A copy that shares no `Rc` with these.
    pub(crate) fn detached(&self) -> Programs {
        // Its other fields are checked above, in a build with `--cfg sendable_refs`.
        let mut copy = self.clone();
        for ProgramSlot { id: _, program } in &mut copy.slots {
            *program = (program.as_deref()).map(|program| Rc::new(program.clone()));
        }
        copy
    }

    /// Files `program` under a fresh id.
    pub(crate) fn insert(&mut self, program: Rc<LoadedProgram>) -> ProgramId {
        self.live += 1;
        let id = if let Some(slot) = self.free.pop() {
            let held = &mut self.slots[usize::cast_from(slot)];
            held.program = Some(program);
            held.id
        } else {
            let slot = u32::try_from(self.slots.len()).expect("fewer than 2^32 program slots");
            let id = ProgramId::new(slot, 0);
            self.slots.push(ProgramSlot {
                id,
                program: Some(program),
            });
            self.packages.push(PackageSlot::default());
            id
        };
        #[cfg(test)]
        self.issued.push(id);
        id
    }

    /// The program `id` names, or `None` once it has been freed.
    #[inline]
    pub(crate) fn get(&self, id: ProgramId) -> Option<&Rc<LoadedProgram>> {
        let held = self.slots.get(usize::cast_from(id.slot()))?;
        if held.id != id {
            return None;
        }
        held.program.as_ref()
    }

    /// How many programs are loaded.
    pub(crate) fn len(&self) -> usize {
        self.live
    }

    /// `id`'s package slot, or `None` once the program is freed.
    #[inline]
    fn package_slot(&self, id: ProgramId) -> Option<&PackageSlot> {
        self.get(id)?;
        self.packages.get(usize::cast_from(id.slot()))
    }

    /// The object standing for `id`'s package, or `None` before one is built
    /// and once the program is freed.
    #[inline]
    pub(crate) fn package(&self, id: ProgramId) -> Option<ObjRef> {
        self.package_slot(id)?.package
    }

    /// Every built package object standing for a loaded program.
    pub(crate) fn packages(&self) -> impl Iterator<Item = ObjRef> + '_ {
        self.packages.iter().filter_map(|held| held.package)
    }

    /// Records `package` as the object standing for `id`'s package, and
    /// answers the hold it keeps on the program. `None` for a freed `id`.
    pub(crate) fn set_package(&mut self, id: ProgramId, package: ObjRef) -> Option<ProgramHold> {
        self.get(id)?;
        let held = &mut self.packages[usize::cast_from(id.slot())];
        let hold = Arc::new(id);
        held.package = Some(package);
        held.holds = Some(Arc::downgrade(&hold));
        Some(ProgramHold(hold))
    }

    /// Frees every program whose package objects have all been dropped, and
    /// answers their ids.
    pub(crate) fn free_unheld(&mut self) -> Vec<ProgramId> {
        let mut freed = Vec::new();
        for (slot, (held, package)) in self.slots.iter_mut().zip(&mut self.packages).enumerate() {
            if held.program.is_none()
                || package
                    .holds
                    .as_ref()
                    .is_none_or(|holds| holds.strong_count() > 0)
            {
                continue;
            }
            freed.push(held.id);
            #[cfg(test)]
            self.freed.push(held.id);
            held.program = None;
            *package = PackageSlot::default();
            self.live -= 1;
            // A slot whose generation would reach the last one is retired, so
            // that the id it holds is never issued.
            let next = held.id.generation() + 1;
            held.id = ProgramId::new(
                u32::try_from(slot).expect("fewer than 2^32 program slots"),
                next,
            );
            if next < u32::MAX {
                self.free.push(held.id.slot());
            }
        }
        freed
    }
}

/// Which package something belongs to.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Package {
    /// The package the interpreter's own classes belong to, whose
    /// `~name` is `REXX`.
    Rexx,
    /// The package a loaded program's own directives install into.
    Program(ProgramId),
}

/// What a class object's own `package` field holds, which is written before
/// anything is built.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum ClassPackage {
    /// The class directive passes the installing package.
    Program(ProgramId),
    /// No package, which is what `~subclass` and `~mixinClass` pass on.
    Null,
}

/// Which code body of which loaded program a cached plan belongs to.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct BodyKey {
    pub(crate) program: ProgramId,
    /// `None` is the program's main body, `Some(index)` is
    /// `directives[index]`'s.
    pub(crate) directive: Option<usize>,
}

impl BodyKey {
    /// Where the body's plan is in its program's row of [`Plans`]: the main
    /// body first, then one place per directive.
    #[inline]
    fn place(self) -> usize {
        self.directive.map_or(0, |index| index + 1)
    }
}

/// The plans of one program's bodies, by [`BodyKey::place`].
#[derive(Debug)]
struct ProgramPlans {
    /// The program they belong to, which a later one in its slot is not.
    program: ProgramId,
    plans: Vec<Option<Rc<Plan>>>,
}

/// Every plan built so far, found by its [`BodyKey`] without hashing: each
/// call and each send that enters a body asks for one.
#[derive(Default, Debug)]
pub(crate) struct Plans {
    /// By [`ProgramId::slot`].
    programs: Vec<Option<ProgramPlans>>,
}

impl Plans {
    #[inline]
    pub(crate) fn get(&self, key: &BodyKey) -> Option<&Rc<Plan>> {
        let row = self
            .programs
            .get(usize::cast_from(key.program.slot()))?
            .as_ref()
            .filter(|row| row.program == key.program)?;
        row.plans.get(key.place())?.as_ref()
    }

    /// Files `plan` under `key`, dropping the plans of a freed program that
    /// had the same slot.
    pub(crate) fn insert(&mut self, key: BodyKey, plan: Rc<Plan>) {
        let slot = usize::cast_from(key.program.slot());
        if self.programs.len() <= slot {
            self.programs.resize_with(slot + 1, || None);
        }
        let held = &mut self.programs[slot];
        if held.as_ref().is_none_or(|row| row.program != key.program) {
            *held = Some(ProgramPlans {
                program: key.program,
                plans: Vec::new(),
            });
        }
        let plans = &mut held.as_mut().expect("filled just now").plans;
        if plans.len() <= key.place() {
            plans.resize(key.place() + 1, None);
        }
        plans[key.place()] = Some(plan);
    }

    /// Drops the plans of every program that `dead` answers true for.
    pub(crate) fn drop_programs(&mut self, dead: impl Fn(&ProgramId) -> bool) {
        for held in &mut self.programs {
            if held.as_ref().is_some_and(|row| dead(&row.program)) {
                *held = None;
            }
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &Rc<Plan>> {
        (self.programs.iter().flatten()).flat_map(|row| row.plans.iter().flatten())
    }

    /// Whether any plan of `program` is held.
    #[cfg(test)]
    pub(crate) fn holds_program(&self, program: ProgramId) -> bool {
        (self.programs.iter().flatten()).any(|row| row.program == program)
    }
}

/// Whether a body is entered as a method, which is the one thing
/// [`Plan::build`] needs to know about its caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BodyKind {
    /// A program's main body or a `::ROUTINE`: entering it binds neither name.
    Plain,
    /// A `::METHOD` or `::ATTRIBUTE` body.
    Method,
}

/// One tail piece of a compound's name, owned.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TailPiece {
    /// A piece that is empty or starts with a digit, so it can never be a
    /// variable name and stands for itself.
    Constant(Box<[u8]>),
    /// A simple variable whose value supplies this piece.
    Variable { name: Box<[u8]>, at: Option<usize> },
}

/// A compound's name, split into the pieces `Interp::tail_key` joins.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CompoundName {
    /// The stem half, its trailing period included (`compound_parts`' own
    /// convention).
    pub(crate) stem: Box<[u8]>,
    /// The slot the plan holding this entry bound `stem` to, so that finding
    /// the stem object at a reference costs an index rather than a hash of the
    /// stem's bytes.
    pub(crate) stem_at: Option<usize>,
    /// The tail pieces in source order.
    pub(crate) tails: Box<[TailPiece]>,
}

impl CompoundName {
    /// Splits one compound-shaped interned spelling.
    pub(crate) fn split(name: &str) -> CompoundName {
        let (stem, tails) = compound_parts(name);
        CompoundName {
            stem: stem.as_bytes().into(),
            stem_at: None,
            tails: tails
                .into_iter()
                .map(|tail| match tail {
                    Tail::Constant(piece) => TailPiece::Constant(piece.as_bytes().into()),
                    Tail::Variable(piece) => TailPiece::Variable {
                        name: piece.as_bytes().into(),
                        at: None,
                    },
                })
                .collect(),
        }
    }
}

/// A table by `SymbolId`, covering the ids from `first` on. A body's table
/// interns its own symbols over the keyword spellings every table shares
/// (`SymbolTable::base_len`), so a body's own ids start well above zero: the
/// table starts at `base_len`, sized up front, and moves `first` down only for
/// a body that names a keyword spelling as a variable (`value = 1`). An
/// `INTERPRET` fragment's plan is then sized by the fragment, not by the
/// keyword set, and a lookup stays one subtraction and one bounds check.
#[derive(Debug, Default)]
pub(crate) struct BySymbol<T> {
    first: usize,
    items: Vec<T>,
}

impl<T: Default> BySymbol<T> {
    /// Every entry the default, for every id `symbols` has handed out.
    fn for_table(symbols: &SymbolTable) -> Self {
        let first = symbols.base_len();
        BySymbol {
            first,
            items: std::iter::repeat_with(T::default)
                .take(symbols.len() - first)
                .collect(),
        }
    }

    /// The entry for `id`, or `None` outside the table.
    #[inline]
    pub(crate) fn get(&self, id: SymbolId) -> Option<&T> {
        // An id below `first` wraps to past the end.
        self.items.get(id.index().wrapping_sub(self.first))
    }

    /// The entry for `id`, moving `first` down to it if it is below. Panics
    /// on an id past the table, which is an id from a different table.
    fn entry(&mut self, id: SymbolId) -> &mut T {
        if id.index() < self.first {
            let added = self.first - id.index();
            self.items
                .splice(0..0, std::iter::repeat_with(T::default).take(added));
            self.first = id.index();
        }
        &mut self.items[id.index() - self.first]
    }

    /// Every entry, in id order.
    #[cfg(test)]
    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    /// Every entry, in id order.
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.items.iter_mut()
    }
}

/// One body's variable-resolution plan, built by one upfront pass at first
/// execution.
#[derive(Debug, Default)]
pub(crate) struct PlanShape {
    pub(crate) names: correxxt_core::NameMap<Box<[u8]>, usize>,
    /// The slots `build` reserved for the names the interpreter assigns on its
    /// own -- `RESULT` after a call that returns a value, `SIGL` on a transfer.
    /// Cached because the alternative is `Interp::slot_of`, which hashes the
    /// name; setting `RESULT` cost 236 user instructions per call against 18
    /// for a slot write.
    pub(crate) result_slot: Option<usize>,
    pub(crate) sigl_slot: Option<usize>,
    /// A method body's `SELF` and `SUPER`, which every send binds.
    pub(crate) self_slot: Option<usize>,
    pub(crate) super_slot: Option<usize>,
    /// The slot per `SymbolId` of the body's own table, `None` where this
    /// pass bound the symbol none.
    pub(crate) by_symbol: BySymbol<Option<usize>>,
    /// The walk's own flag, and scratch: `note_instruction` clears it when the
    /// instruction it is walking can change the `TRACE` setting in force, and
    /// [`Plan::build`] sets it again in front of each one. It means nothing
    /// once that walk has finished.
    keeps_the_trace_setting: bool,
    /// What each instruction does to the `TRACE` setting in force, by index --
    /// the optimizing function `crate::ir::trace_flow` runs its forward
    /// analysis over, and the whole of what lets a compiled stream decide at
    /// compile time which value echoes it carries rather than gating each one.
    trace_events: Box<[TraceEvent]>,
    /// The static clause indent of every instruction in this body, by index.
    pub(crate) indents: Box<[usize]>,
    /// The 1-based source line every instruction in this body sits on, by
    /// index -- empty for a body built without a source, which is the
    /// fragment case `build`'s own parameter documents.
    pub(crate) lines: Box<[usize]>,
    /// How a compound-shaped symbol this body names splits, by
    /// `SymbolId::index`, `None` where this pass recorded nothing for it.
    pub(crate) compounds: BySymbol<Option<CompoundName>>,
    /// Whether this is a method body whose first instruction past an `EXPOSE`
    /// is a `TRACE` naming a label-tracing letter, whose `>I>` is traced before
    /// the method's guard lock is reserved.
    pub(crate) traces_entry_early: bool,
    /// Each statically prepared PARSE piece carries text, never a heap reference.
    literal_parses: Vec<(usize, Vec<(u32, correxxt_core::CarriedText)>)>,
}

/// An interpreter's mutable state for one immutable variable-resolution shape.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    shape: Arc<PlanShape>,
    /// Per slot, where the name an `EXPOSE` bound it to last sat in an
    /// object's pools. On the plan rather than on the binding so that it
    /// outlives the activation: every object of a class keeps its pools in
    /// one order, so the place a method body found a name on one receiver is
    /// where the next receiver holds it too. Sized to the plan's own slots; a
    /// slot past them, or a fragment's, goes without.
    pub(crate) pool_hints: Box<[correxxt_core::PoolHint]>,
    /// The spelling an `EXPOSE` binds each symbol under, made once and shared
    /// by every binding of it.
    exposed_names: BySymbol<std::cell::OnceCell<Rc<[u8]>>>,
    /// What this body's `USE LOCAL` binds, worked out at its first call and
    /// shared by every later one.
    pub(crate) use_local: std::cell::OnceCell<Rc<UseLocalPlan>>,
    /// Which paths through a started method can return on the host. A
    /// method that always needs a worker keeps `None` without a box.
    local_return: std::cell::OnceCell<Option<Box<ReturnPlan>>>,
    last_chunk: LastChunk,
    #[cfg(feature = "adaptive")]
    pub(crate) adaptive: crate::dispatch::adaptive::Site,
    /// The message name this body was last entered under
    /// ([`Plan::invocation_name`]).
    entered_as: std::cell::RefCell<Option<Rc<[u8]>>>,
}

impl std::ops::Deref for Plan {
    type Target = PlanShape;

    #[inline(always)]
    fn deref(&self) -> &PlanShape {
        &self.shape
    }
}

/// What a method body's `USE LOCAL` does on every call, worked out once:
/// which names stay local, and which of the plan's slots bind to the
/// receiver's pool and under what name. Only the names a call meets that the
/// plan does not hold (`Activation::extra`) differ between calls.
#[derive(Debug)]
pub(crate) struct UseLocalPlan {
    /// The names the instruction lists, which a later call checks it is
    /// running the same instruction by.
    pub(crate) listed: Box<[Box<[u8]>]>,
    /// What `AutoExpose::local` holds: the listed names and `SELF`, `SUPER`,
    /// `RC`, `SIGL` and `RESULT`.
    pub(crate) local: Rc<[Box<[u8]>]>,
    /// Every plan slot that binds to the pool, in slot order, with the name
    /// it binds under: each of the plan's names that is neither local nor
    /// compound.
    pub(crate) bound: Box<[(usize, Rc<[u8]>)]>,
}

/// Whether `body`'s first instruction past an `EXPOSE` is a `TRACE` naming a
/// label-tracing letter.
fn traces_entry_early(body: &CodeBody) -> bool {
    let mut instructions = body
        .instructions
        .iter()
        .map(|instruction| &instruction.kind);
    let first = match instructions.next() {
        Some(InstructionKind::Expose { .. }) => instructions.next(),
        first => first,
    };
    matches!(
        first,
        Some(InstructionKind::Trace(correxxt_parse::Trace::Setting(bytes)))
            if crate::trace::parse_trace_request(bytes)
                .is_ok_and(|request| request.setting.is_some_and(|mode| mode.labels))
    )
}

/// The chunk [`Interp::chunk_for`] last answered for a plan, with the key and
/// setting it answered it for. The cache never replaces an entry, so this
/// stays the cache's own answer.
#[derive(Default)]
struct LastChunk(std::cell::RefCell<Option<(BodyKey, ChunkTrace, Rc<crate::ir::Chunk>)>>);

impl std::fmt::Debug for LastChunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LastChunk")
    }
}

impl Plan {
    /// Analyse the body once, including when every path calls out. Receiver
    /// lookup, argument checks and completion observers belong to each send.
    pub(crate) fn local_return(
        &self,
        body: &CodeBody,
        symbols: &SymbolTable,
        chunk: &crate::ir::Chunk,
    ) -> Option<&ReturnPlan> {
        self.local_return
            .get_or_init(|| {
                #[cfg(test)]
                tests::RETURN_PLANS.with(|count| count.set(count.get() + 1));
                ReturnPlan::build(body, symbols, chunk).map(Box::new)
            })
            .as_deref()
    }

    /// The chunk [`Interp::chunk_for`] last answered for this plan, if it
    /// answered it for `key` under `trace`.
    #[inline(always)]
    pub(crate) fn last_chunk(
        &self,
        key: BodyKey,
        trace: ChunkTrace,
    ) -> Option<Rc<crate::ir::Chunk>> {
        match &*self.last_chunk.0.borrow() {
            Some((last_key, last_trace, chunk)) if *last_key == key && *last_trace == trace => {
                Some(Rc::clone(chunk))
            }
            _ => None,
        }
    }

    /// `name` for the calling convention of a send that enters this body,
    /// shared with the last send that entered it when the bytes are the same.
    /// A body answers to one name in nearly every program, where consecutive
    /// sends seldom do.
    #[inline]
    pub(crate) fn invocation_name(&self, name: &[u8]) -> Rc<[u8]> {
        if let Some(last) = &*self.entered_as.borrow()
            && **last == *name
        {
            #[cfg(test)]
            tests::count_reused_invocation_name();
            return Rc::clone(last);
        }
        self.new_invocation_name(name)
    }

    /// [`Plan::invocation_name`] for a name other than the last one.
    #[cold]
    #[inline(never)]
    fn new_invocation_name(&self, name: &[u8]) -> Rc<[u8]> {
        let shared: Rc<[u8]> = Rc::from(name);
        *self.entered_as.borrow_mut() = Some(Rc::clone(&shared));
        shared
    }

    /// Forgets the chunk [`Interp::chunk_for`] last answered for this plan, so the next
    /// lookup asks the cache.
    pub(crate) fn forget_last_chunk(&self) {
        *self.last_chunk.0.borrow_mut() = None;
    }

    /// The static clause indent of `target`.
    pub(crate) fn indent_of(&self, instructions: &[Instruction], target: usize) -> usize {
        match self.indents.get(target) {
            Some(indent) => *indent,
            None => crate::run::static_indent(instructions, target),
        }
    }

    /// The 1-based source line `target`'s own clause starts on.
    pub(crate) fn line_at(
        &self,
        instruction: &Instruction,
        source: &ProgramSource,
        target: usize,
    ) -> usize {
        match self.lines.get(target) {
            Some(line) => {
                debug_assert_eq!(
                    *line,
                    source.line_of(instruction.clause_span.start),
                    "the plan's line table answers {line} for instruction {target}, and the \
                     source it is being read against puts that clause on another line -- so \
                     this plan was built from a different source"
                );
                *line
            }
            None => source.line_of(instruction.clause_span.start),
        }
    }

    /// [`Plan::trace_events`], or an empty slice for a plan built without the
    /// walk that fills it.
    pub(crate) fn trace_events(&self) -> &[TraceEvent] {
        &self.trace_events
    }

    /// The spelling `id` is exposed under, shared rather than copied per
    /// binding.
    pub(crate) fn exposed_name(&self, id: SymbolId, symbols: &SymbolTable) -> Rc<[u8]> {
        let spelled = || Rc::from(symbols.name(id).as_bytes());
        match self.exposed_names.get(id) {
            Some(cell) => Rc::clone(cell.get_or_init(spelled)),
            None => spelled(),
        }
    }

    /// Build an uncached shape for a fragment or an independently compiled body.
    pub(crate) fn build(
        body: &CodeBody,
        symbols: &SymbolTable,
        source: Option<&ProgramSource>,
        kind: BodyKind,
    ) -> Plan {
        Self::of(
            Arc::new(PlanShape::build(body, symbols, source, kind)),
            symbols,
        )
    }

    fn of(shape: Arc<PlanShape>, symbols: &SymbolTable) -> Self {
        let pool_hints = std::iter::repeat_with(correxxt_core::PoolHint::default)
            .take(shape.names.len())
            .collect();
        Self {
            shape,
            pool_hints,
            exposed_names: BySymbol::for_table(symbols),
            use_local: Default::default(),
            local_return: Default::default(),
            last_chunk: Default::default(),
            #[cfg(feature = "adaptive")]
            adaptive: Default::default(),
            entered_as: Default::default(),
        }
    }
}

impl PlanShape {
    /// Retained allocation bytes, including nested name and literal tables.
    /// The cache also bounds entry count, accounting for its own bookkeeping.
    pub(crate) fn cache_bytes(&self) -> usize {
        let mut bytes = size_of::<Self>()
            + self.names.capacity() * (size_of::<(Box<[u8]>, usize)>() + 1)
            + self.by_symbol.items.capacity() * size_of::<Option<usize>>()
            + self.compounds.items.capacity() * size_of::<Option<CompoundName>>()
            + self.trace_events.len() * size_of::<TraceEvent>()
            + (self.indents.len() + self.lines.len()) * size_of::<usize>()
            + self.literal_parses.capacity()
                * size_of::<(usize, Vec<(u32, correxxt_core::CarriedText)>)>();
        bytes += self.names.keys().map(|name| name.len()).sum::<usize>();
        for entry in self.compounds.items.iter().flatten() {
            bytes += entry.stem.len() + entry.tails.len() * size_of::<TailPiece>();
            for piece in &*entry.tails {
                bytes += match piece {
                    TailPiece::Constant(bytes) => bytes.len(),
                    TailPiece::Variable { name, .. } => name.len(),
                };
            }
        }
        bytes += self
            .literal_parses
            .iter()
            .map(|(_, writes)| writes.capacity() * size_of::<(u32, correxxt_core::CarriedText)>())
            .sum::<usize>();
        bytes
    }

    /// How the compound `id` names splits, if this plan's pass saw it.
    pub(crate) fn compound(&self, id: SymbolId) -> Option<&CompoundName> {
        self.compounds.get(id)?.as_ref()
    }

    /// Walks `body` once and returns a finished table, built by one
    /// upfront pass rather than populated lazily one name at a time.
    fn build(
        body: &CodeBody,
        symbols: &SymbolTable,
        source: Option<&ProgramSource>,
        kind: BodyKind,
    ) -> PlanShape {
        // `compounds` is sized here rather than filled as names arrive,
        // because `bind`/`note_compound_name` write into it by id and an id
        // is only an index into a table of that table's own length.
        let mut plan = PlanShape {
            compounds: BySymbol::for_table(symbols),
            // Sized here for the reason `compounds` above is, and indexed the
            // same way: `bind` writes it by `SymbolId::index()`, and an id is
            // only an index into a table of that table's own length.
            by_symbol: BySymbol::for_table(symbols),
            ..PlanShape::default()
        };
        let mut trace_events = Vec::with_capacity(body.instructions.len());
        for (index, instruction) in body.instructions.iter().enumerate() {
            // Set again in front of each instruction and read back after it,
            // because `note_instruction` only ever clears the flag: the walk
            // would otherwise report every instruction after the first
            // retracing one as retracing too.
            plan.keeps_the_trace_setting = true;
            plan.note_instruction(body, &instruction.kind, symbols);
            if let InstructionKind::Parse(parse) = &instruction.kind
                && let Some(writes) =
                    crate::parse_template::literal_writes(body, parse, &plan, symbols)
            {
                plan.literal_parses.push((index, writes));
            }
            trace_events.push(match (plan.keeps_the_trace_setting, &instruction.kind) {
                (true, _) => TraceEvent::Keeps,
                (false, InstructionKind::Trace(setting)) => {
                    crate::trace::literal_trace_event(setting)
                }
                (false, _) => TraceEvent::Unknown,
            });
        }
        plan.trace_events = trace_events.into_boxed_slice();
        // **`RESULT`, `RC` and `SIGL` get a slot whether or not the body
        // mentions them**. Registered after the body's own names rather than
        // before them, because only being *in* the plan matters here and taking
        // the low indices would renumber every slot this crate's tests pin.
        plan.result_slot = Some(plan.slot_for(b"RESULT"));
        plan.slot_for(b"RC");
        plan.sigl_slot = Some(plan.slot_for(b"SIGL"));
        // **`SELF` and `SUPER` for the same reason, in a method body only.**
        // `Interp::begin_method` binds both on every send through
        // `Interp::slot_of`, whose third source grows the frame and records
        // the name in `Activation::extra` -- so a method body that never
        // mentions either name paid two boxed keys and two map inserts per
        // send, which is exactly the cost the paragraph above describes for
        // `RESULT`. Measured on `bench/programs/dispatch.rex`, `slot_of`
        // reached from that binding was the largest single caller of `extra`.
        if kind == BodyKind::Method {
            plan.self_slot = Some(plan.slot_for(b"SELF"));
            plan.super_slot = Some(plan.slot_for(b"SUPER"));
            plan.traces_entry_early = traces_entry_early(body);
        }
        plan.indents = crate::run::all_indents(&body.instructions);
        if let Some(source) = source {
            plan.lines = body
                .instructions
                .iter()
                .map(|instruction| source.line_of(instruction.clause_span.start))
                .collect();
        }
        plan
    }

    pub(crate) fn literal_parse(
        &self,
        index: usize,
    ) -> Option<&[(u32, correxxt_core::CarriedText)]> {
        let at = self
            .literal_parses
            .binary_search_by_key(&index, |(at, _)| *at)
            .ok()?;
        Some(&self.literal_parses[at].1)
    }

    /// Registers every name one instruction's own fields could read -- the
    /// exhaustive match `build`'s doc comment describes, factored out to
    /// its own function because the match itself, covering every
    /// `InstructionKind` variant, does not fit inside a loop body and stay
    /// readable.
    fn note_instruction(&mut self, body: &CodeBody, kind: &InstructionKind, symbols: &SymbolTable) {
        match kind {
            InstructionKind::Assignment { target, value } => {
                self.note(&body.exprs, *target, symbols);
                self.note(&body.exprs, *value, symbols);
            }
            InstructionKind::Message { term, value } => {
                self.note(&body.exprs, *term, symbols);
                self.note_opt(&body.exprs, value.as_ref().copied(), symbols);
            }
            InstructionKind::Command { expression }
            | InstructionKind::Push { expression }
            | InstructionKind::Queue { expression }
            | InstructionKind::Say { expression }
            | InstructionKind::Return { expression }
            | InstructionKind::Exit { expression }
            | InstructionKind::Reply { expression }
            | InstructionKind::Numeric { expression, .. } => {
                self.note_opt(&body.exprs, expression.as_ref().copied(), symbols)
            }
            InstructionKind::Interpret { expression } | InstructionKind::Options { expression } => {
                self.keeps_the_trace_setting = false;
                self.note(&body.exprs, *expression, symbols);
            }
            InstructionKind::Do(loop_) | InstructionKind::Loop(loop_) => {
                self.note_loop(body, loop_, symbols);
            }
            InstructionKind::If { condition, .. } | InstructionKind::When { condition, .. } => {
                self.note(&body.exprs, *condition, symbols);
            }
            InstructionKind::WhenCase { values, .. } => {
                for value in values {
                    self.note(&body.exprs, *value, symbols);
                }
            }
            InstructionKind::Select { case, .. } => {
                self.note_opt(&body.exprs, case.as_ref().copied(), symbols)
            }
            InstructionKind::Catch(handler) => {
                self.note_opt(&body.exprs, handler.variable.as_ref().copied(), symbols);
                for condition in &handler.conditions {
                    if let Some(correxxt_parse::CatchCode::Variable(name)) = condition.code {
                        self.note_variable_ref(&VariableRef::Direct(name), symbols);
                    }
                }
            }
            // No expression and no data variable: `Select`'s own `label`
            // and `Leave`/`Iterate`/`End`'s `name` are *block* labels
            // matched against `LEAVE`/`ITERATE`/`END`, never read through
            // `slot_of` -- the same distinction `note_loop` draws for a
            // `DO`/`LOOP`'s own `label`, below.
            InstructionKind::Label { .. }
            | InstructionKind::Then
            | InstructionKind::Else { .. }
            | InstructionKind::Otherwise
            | InstructionKind::Finally { .. }
            | InstructionKind::Leave { .. }
            | InstructionKind::Iterate { .. }
            | InstructionKind::End { .. }
            | InstructionKind::Nop => {}
            InstructionKind::Drop { variables }
            | InstructionKind::Expose { variables }
            | InstructionKind::Procedure { variables } => {
                for variable in variables {
                    self.note_variable_ref(variable, symbols);
                }
            }
            InstructionKind::Parse(parse)
            | InstructionKind::Arg(parse)
            | InstructionKind::Pull(parse) => self.note_parse(body, parse, symbols),
            InstructionKind::Call(call) => self.note_call(body, call, symbols),
            InstructionKind::Signal(signal) => {
                if let Signal::Value(expr) = &**signal {
                    self.note(&body.exprs, *expr, symbols);
                }
                // `Label`/`Trap` name a label or a condition, neither a
                // data variable.
            }
            InstructionKind::Guard(guard) => {
                self.note_opt(&body.exprs, guard.condition.as_ref().copied(), symbols)
            }
            InstructionKind::Forward(forward) => {
                self.note_opt(&body.exprs, forward.to.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, forward.message.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, forward.class.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, forward.arguments.as_ref().copied(), symbols);
                if let Some(items) = &forward.array {
                    self.note_args(&body.exprs, items, symbols);
                }
            }
            InstructionKind::Raise(raise) | InstructionKind::Throw(raise) => {
                self.note_opt(&body.exprs, raise.rc.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, raise.description.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, raise.additional.as_ref().copied(), symbols);
                if let Some(items) = &raise.array {
                    self.note_args(&body.exprs, items, symbols);
                }
                if let Some(result) = &raise.result {
                    self.note_opt(&body.exprs, result.value.as_ref().copied(), symbols);
                }
            }
            InstructionKind::Use(use_) => match &**use_ {
                Use::Arg { targets, .. } => {
                    for target in targets.iter().flatten() {
                        self.note(&body.exprs, target.target, symbols);
                        self.note_opt(&body.exprs, target.default.as_ref().copied(), symbols);
                    }
                }
                Use::Local { variables } => {
                    for variable in variables {
                        self.note_variable_ref(variable, symbols);
                    }
                }
            },
            InstructionKind::Address(address) => {
                self.note_opt(&body.exprs, address.dynamic.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, address.command.as_ref().copied(), symbols);
                if let Some(io) = &address.io {
                    for redirection in [&io.input, &io.output, &io.error] {
                        match redirection {
                            // `STEM name.`: the same single, complete,
                            // interned symbol a bare `NodeKind::Stem` read
                            // is, so it gets the same treatment `note`
                            // gives one, id and all.
                            Redirection::Stem(id) => self.bind(*id, symbols.name(*id)),
                            Redirection::Stream(expr) | Redirection::Using(expr) => {
                                self.note(&body.exprs, *expr, symbols);
                            }
                            Redirection::Default | Redirection::Normal => {}
                        }
                    }
                }
            }
            InstructionKind::Trace(trace) => {
                self.keeps_the_trace_setting = false;
                if let Trace::Value(expr) = trace {
                    self.note(&body.exprs, *expr, symbols);
                }
            }
        }
    }

    /// A `DO`/`LOOP` header's own names: `COUNTER`/control variables (bound,
    /// since each is one complete, interned symbol with its own id, the
    /// same treatment `note` gives a bare `Variable`) and every expression
    /// its kind and its trailing `WHILE`/`UNTIL` carry.
    fn note_loop(&mut self, body: &CodeBody, loop_: &Loop, symbols: &SymbolTable) {
        if let Some(counter) = loop_.counter {
            self.bind(counter, symbols.name(counter));
        }
        match &loop_.kind {
            LoopKind::Simple | LoopKind::Forever => {}
            LoopKind::Count(count) => self.note_opt(&body.exprs, count.as_ref().copied(), symbols),
            LoopKind::Controlled(controlled) => {
                self.bind(controlled.control, symbols.name(controlled.control));
                self.note(&body.exprs, controlled.initial, symbols);
                self.note_opt(&body.exprs, controlled.to.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, controlled.by.as_ref().copied(), symbols);
                self.note_opt(&body.exprs, controlled.for_count, symbols);
            }
            LoopKind::Over {
                control,
                target,
                for_count,
            } => {
                self.bind(*control, symbols.name(*control));
                self.note(&body.exprs, *target, symbols);
                self.note_opt(&body.exprs, for_count.as_ref().copied(), symbols);
            }
            LoopKind::With {
                index,
                item,
                target,
                for_count,
            } => {
                if let Some(index) = index {
                    self.bind(*index, symbols.name(*index));
                }
                if let Some(item) = item {
                    self.bind(*item, symbols.name(*item));
                }
                self.note(&body.exprs, *target, symbols);
                self.note_opt(&body.exprs, for_count.as_ref().copied(), symbols);
            }
        }
        if let Some(conditional) = &loop_.conditional {
            self.note(&body.exprs, conditional.condition, symbols);
        }
    }

    /// A `PARSE`/`ARG`/`PULL` instruction's own names: `PARSE VAR name`'s
    /// source variable (read from, so bound the same way any read is), any
    /// expression a `VALUE` source or a trigger's pattern carries, and
    /// every template target -- already expressions (`ast.rs`'s own doc: a
    /// dropped `.` placeholder aside, a target is a `Variable`/`Stem`/
    /// `Compound` node), so `note` alone is enough for them.
    fn note_parse(&mut self, body: &CodeBody, parse: &Parse, symbols: &SymbolTable) {
        match &parse.source {
            ParseSource::Var(id) => self.bind(*id, symbols.name(*id)),
            ParseSource::Value(expr) => self.note_opt(&body.exprs, expr.as_ref().copied(), symbols),
            ParseSource::Arg
            | ParseSource::LineIn
            | ParseSource::Pull
            | ParseSource::Source
            | ParseSource::Version => {}
        }
        for trigger in parse.template.iter().flatten() {
            self.note_opt(&body.exprs, trigger.place.expression(), symbols);
            self.note_args(&body.exprs, &trigger.targets, symbols);
        }
    }

    /// A `CALL`'s own names: a dynamic target and every argument. `Named`'s
    /// own `name`/`literal` and `Qualified`'s `namespace`/`name` are a
    /// routine name and a namespace, resolved by their own search, never
    /// through `slot_of`; `Trap` names a condition, not a variable.
    fn note_call(&mut self, body: &CodeBody, call: &Call, symbols: &SymbolTable) {
        match call {
            Call::Named { name, args, .. } => {
                if names_trace(name) {
                    self.keeps_the_trace_setting = false;
                }
                self.note_args(&body.exprs, args, symbols);
            }
            Call::Qualified { name, args, .. } => {
                if names_trace(symbols.name(*name).as_bytes()) {
                    self.keeps_the_trace_setting = false;
                }
                self.note_args(&body.exprs, args, symbols);
            }
            Call::Dynamic { target, args } => {
                // The target is a run-time value, so this cannot be read here.
                self.keeps_the_trace_setting = false;
                self.note(&body.exprs, *target, symbols);
                self.note_args(&body.exprs, args, symbols);
            }
            Call::Trap(_) => {}
        }
    }

    /// One `Drop`/`Expose`/`Procedure`/`Use Local` target.
    fn note_variable_ref(&mut self, var_ref: &VariableRef, symbols: &SymbolTable) {
        let (VariableRef::Direct(id) | VariableRef::Indirect(id)) = *var_ref;
        let name = symbols.name(id);
        if name.contains('.') {
            self.note_compound_name(id, name);
        } else {
            self.bind(id, name);
        }
    }

    /// Registers every name a compound-shaped spelling's decomposition
    /// touches: the stem itself, and any tail piece that is a variable
    /// -- a constant piece (a bare digit run, or the empty piece a
    /// trailing period leaves) names nothing. `name` is either a `Compound`
    /// expression's own interned spelling, or a `Drop`/`Expose`/
    /// `Procedure`/`Use Local` target's, once `note_variable_ref` has
    /// already established it is compound- or stem-shaped.
    fn note_compound_name(&mut self, id: SymbolId, name: &str) {
        let mut entry = CompoundName::split(name);
        // The stem's slot, kept for the same reason each piece's is: a
        // compound reference reads or writes the stem object through it, so
        // finding it costs an index into the frame instead of hashing the
        // stem's bytes at every reference.
        entry.stem_at = Some(self.slot_for(&entry.stem));
        for piece in &mut entry.tails {
            if let TailPiece::Variable { name, at } = piece {
                // The slot this pass was already computing and dropping. It
                // is kept on the piece so that resolving the piece at a
                // reference costs an index into the frame instead of hashing
                // the name: measured by `perf record` over
                // `samples/rexxcps.rex` at `5dc12a403`, before this work
                // (`REXX_ENGINE=ir`, `count=100`/`averaging=100`, 999 Hz),
                // hashing a `&[u8]` was 4.43% of self time with SipHash's own
                // `write` at a further 3.29% and `Interp::slot_of` at 1.72%.
                // The commit belongs with the figures: this function is what
                // takes that work out, so re-profiling at head will not find
                // them.
                *at = Some(self.slot_for(name));
            }
        }
        *self.compounds.entry(id) = Some(entry);
    }

    /// Assigns slots to every variable the slot rooted at `root` names, in
    /// source order. One pass over the slot's range: index order puts every
    /// node after its children and each child's range after its elder
    /// sibling's, so the names a node holds come in the order they are
    /// written, and only a leaf names one.
    fn note(&mut self, exprs: &Exprs, root: ExprId, symbols: &SymbolTable) {
        for node in exprs.range(root) {
            match node.kind() {
                NodeKind::Variable(id)
                | NodeKind::Stem(id)
                | NodeKind::VariableReference { symbol: id, .. } => {
                    self.bind(*id, symbols.name(*id));
                }
                NodeKind::Compound(id) => self.note_compound_name(*id, symbols.name(*id)),
                NodeKind::Call { target, .. } => {
                    let named = match target {
                        CallTarget::Symbol(id) => names_trace(symbols.name(*id).as_bytes()),
                        CallTarget::Literal(bytes) => names_trace(exprs.bytes(*bytes)),
                    };
                    if named {
                        self.keeps_the_trace_setting = false;
                    }
                }
                NodeKind::QualifiedCall { name, .. } => {
                    if names_trace(symbols.name(*name).as_bytes()) {
                        self.keeps_the_trace_setting = false;
                    }
                }
                // A literal, a constant (its value is its own spelling, never
                // a variable) and a `.name` environment symbol (resolved
                // through the class/environment lookup, never `slot_of`)
                // name nothing. A namespace:name class resolver names a
                // class, not a variable, either. An operator, a message, a
                // list and an omitted position hold no name of their own.
                NodeKind::Literal(_)
                | NodeKind::Constant(_)
                | NodeKind::DotVariable(_)
                | NodeKind::ClassResolver { .. }
                | NodeKind::Omitted
                | NodeKind::Prefix { .. }
                | NodeKind::Binary { .. }
                | NodeKind::Message { .. }
                | NodeKind::List(_)
                | NodeKind::Logical(_) => {}
            }
        }
    }

    /// `note` for an optional expression: an omitted argument, a `Say` with
    /// nothing after it, and every other `Option<ExprId>` field this module
    /// walks share this one shape rather than each writing its own `if let`.
    fn note_opt(&mut self, exprs: &Exprs, expr: Option<ExprId>, symbols: &SymbolTable) {
        if let Some(expr) = expr {
            self.note(exprs, expr, symbols);
        }
    }

    /// `note` for an argument list, an omitted position skipped -- the
    /// list shape a call's arguments, a list's elements and a
    /// `PARSE` template's targets all share.
    fn note_args(&mut self, exprs: &Exprs, args: &[Option<ExprId>], symbols: &SymbolTable) {
        for &arg in args.iter().flatten() {
            self.note(exprs, arg, symbols);
        }
    }

    /// Binds `name` to a slot, and `id` to the same one.
    fn bind(&mut self, id: SymbolId, name: &str) {
        let slot = self.slot_for(name.as_bytes());
        *self.by_symbol.entry(id) = Some(slot);
        if name.contains('.') {
            self.compounds.entry(id).get_or_insert_with(|| {
                let mut entry = CompoundName::split(name);
                if shape_of(name.as_bytes()) == NameShape::Stem {
                    entry.stem_at = Some(slot);
                }
                entry
            });
        }
    }

    /// Assigns `name` a slot, reusing one already assigned to the identical
    /// spelling. The name-only half of `bind`, factored out because a
    /// compound's stem prefix and tail-piece variables have no `SymbolId`
    /// to bind alongside them (`note_compound_name`'s own doc comment says
    /// why) and so go through this directly.
    /// The slot this pass bound `id` to, or `None` when it bound it none.
    pub(crate) fn slot_for_symbol(&self, id: SymbolId) -> Option<usize> {
        self.by_symbol.get(id).copied().flatten()
    }

    fn slot_for(&mut self, name: &[u8]) -> usize {
        let next = self.names.len();
        *self.names.entry(name.into()).or_insert(next)
    }

    pub(crate) fn len(&self) -> usize {
        self.names.len()
    }

    /// Looks up `name` in this plan alone: the first of the two steps of the
    /// resolution order, `plan.slot_of(name).or_else(|| extra.get(name))`.
    /// Consults neither `extra` nor growth -- `Interp::slot_of` is the full
    /// three-source resolution this is one third of.
    pub(crate) fn slot_of(&self, name: &[u8]) -> Option<usize> {
        self.names.get(name).copied()
    }
}

impl Interp {
    /// The plan for one body, from the cache or built and cached on
    /// `Interp` rather than on the body, because an `Rc<Program>` gives
    /// shared immutable access and nothing can be written into a `CodeBody`
    /// reached through one).
    pub(crate) fn plan_for(
        &mut self,
        key: BodyKey,
        body: &CodeBody,
        symbols: &SymbolTable,
        source: &ProgramSource,
    ) -> Rc<Plan> {
        if let Some(plan) = self.plans.get(&key) {
            return Rc::clone(plan);
        }
        self.new_plan(key, body, symbols, source)
    }

    /// [`Interp::plan_for`] for a body with no plan yet.
    #[cold]
    #[inline(never)]
    fn new_plan(
        &mut self,
        key: BodyKey,
        body: &CodeBody,
        symbols: &SymbolTable,
        source: &ProgramSource,
    ) -> Rc<Plan> {
        let kind = self.body_kind(key);
        let make = || Arc::new(PlanShape::build(body, symbols, Some(source), kind));
        let shared = self
            .programs
            .get(key.program)
            .and_then(|program| program.shared_body(key.directive, body, symbols, source));
        let shape = match shared {
            Some(program) => crate::loaded::plan_shape(program, key.directive, make),
            None => make(),
        };
        let plan = Rc::new(Plan::of(shape, symbols));
        self.plans.insert(key, Rc::clone(&plan));
        plan
    }

    /// Whether the body `key` names is entered as a method.
    fn body_kind(&self, key: BodyKey) -> BodyKind {
        let Some(index) = key.directive else {
            return BodyKind::Plain;
        };
        let kind = self
            .programs
            .get(key.program)
            .and_then(|program| program.directives.get(index))
            .map(|directive| &directive.kind);
        match kind {
            Some(DirectiveKind::Method(_) | DirectiveKind::Attribute(_)) => BodyKind::Method,
            _ => BodyKind::Plain,
        }
    }

    /// The chunk for one body **under one trace setting**, from the cache or
    /// compiled and cached, keyed as plans are plus the trace setting. A body
    /// refused for a width is not cached: each entry compiles it again and
    /// refuses it again. Only [`Refused::Operand`], a compiler defect (a
    /// register outside the chunk, or a body shape the parser and the image
    /// decoder never build), counts in `chunks_refused`.
    ///
    /// [`Refused::Operand`]: crate::ir::Refused::Operand
    pub(crate) fn chunk_for(
        &mut self,
        key: BodyKey,
        trace: ChunkTrace,
        body: &CodeBody,
        symbols: &SymbolTable,
        plan: &Plan,
    ) -> Result<Rc<crate::ir::Chunk>, crate::ir::Refused> {
        if let Some(chunk) = plan.last_chunk(key, trace) {
            return Ok(chunk);
        }
        let chunk = match self.chunks.get(&(key, trace)) {
            Some(chunk) => Rc::clone(chunk),
            None => {
                let compile = || self.compile_chunk(body, symbols, plan, trace);
                let settled = !self.clause_exits && !self.trace_switchable;
                let shared = self
                    .programs
                    .get(key.program)
                    .and_then(|program| {
                        program.shared_body(key.directive, body, symbols, &program.source)
                    })
                    .filter(|_| {
                        self.plans
                            .get(&key)
                            .is_some_and(|known| std::ptr::eq(known.as_ref(), plan))
                    });
                let result = match shared {
                    Some(program) => {
                        crate::loaded::chunk(program, key.directive, trace, settled, compile)
                    }
                    None => compile(),
                };
                match result {
                    Ok(chunk) => {
                        let chunk = Rc::new(chunk);
                        self.chunks.insert((key, trace), Rc::clone(&chunk));
                        chunk
                    }
                    Err(refused) => {
                        if matches!(refused, crate::ir::Refused::Operand) {
                            self.chunks_refused += 1;
                        }
                        return Err(refused);
                    }
                }
            }
        };
        *plan.last_chunk.0.borrow_mut() = Some((key, trace, Rc::clone(&chunk)));
        Ok(chunk)
    }

    /// `body` compiled under `trace`, settling each clause's trace setting at compile time
    /// unless something outside the body can switch it between two of its clauses: a clause
    /// exit, or another thread's `RexxSetTrace` or `SetTrace`.
    pub(crate) fn compile_chunk(
        &self,
        body: &CodeBody,
        symbols: &SymbolTable,
        plan: &Plan,
        trace: ChunkTrace,
    ) -> Result<crate::ir::Chunk, crate::ir::Refused> {
        if self.clause_exits || self.trace_switchable {
            crate::ir::compile_unsettled(body, symbols, plan, trace)
        } else {
            crate::ir::compile(body, symbols, plan, trace)
        }
    }

    /// The first `SetTrace` served on the instance (`r[native.threads.trace]`), or the first
    /// `SetThreadTrace`: from here on every body compiles unsettled, and each cached chunk is
    /// retired, so a body compiles again the next time it is entered. A frame running a
    /// retired chunk keeps it to the end of that run, which is what
    /// `r[native.threads.trace.deviation.166]` declares.
    #[cold]
    pub(crate) fn make_trace_switchable(&mut self) {
        if self.trace_switchable {
            return;
        }
        self.trace_switchable = true;
        // Frames hold their chunk by `Rc`, so taking it out of the cache frees nothing a
        // frame runs. The resources a chunk holds go when its program does.
        self.retired_chunks
            .extend(self.chunks.drain().map(|((key, _), chunk)| (key, chunk)));
        for plan in self.plans.values() {
            plan.forget_last_chunk();
        }
    }

    /// The slot `name` resolves to in the current frame, allocating one if it
    /// resolves to none.
    pub(crate) fn bound_slot_of(&self, name: &[u8]) -> Option<usize> {
        let activation = self.activation();
        activation
            .plan
            .slot_of(name)
            .or_else(|| activation.extra.get(name))
    }

    pub(crate) fn slot_of(&mut self, name: &[u8]) -> usize {
        let activation = self.activation();
        if let Some(slot) = activation.plan.slot_of(name) {
            return slot;
        }
        if let Some(slot) = activation.extra.get(name) {
            return slot;
        }
        let frame = activation.frame;
        let slot = self.roots.activity_mut().grow_slots_of(frame, 1);
        let seed = self.hash_seed;
        self.activation_mut().extra.insert(seed, name.into(), slot);
        if let Some(auto) =
            (self.activation().cold.as_deref()).and_then(|cold| cold.auto_expose.clone())
        {
            self.auto_expose_slot(&auto, slot, name.into());
        }
        slot
    }

    /// Resolves a fragment's own `SymbolId`s to slots in the **enclosing**
    /// frame. Out of line: inlined into `Interp::prepare_text`, the register
    /// allocation of its loops moves with unrelated changes to the interpreter.
    #[inline(never)]
    pub(crate) fn fragment_plan(&mut self, fragment: &Fragment) -> Plan {
        // The same upfront pass, run against the fragment's own body, which
        // numbers its names 0..n in walk order. Those numbers are local to the
        // fragment and mean nothing to the enclosing frame; the loop below is
        // what translates them.
        // `BodyKind::Plain` whatever body the `INTERPRET` sits in: this plan
        // is a numbering of the *fragment's* names, and every name in it is
        // resolved against the enclosing frame below. `SELF` and `SUPER` are
        // already bound there when that frame is a method's, so asking for
        // them here would allocate nothing and change nothing -- and when it
        // is not a method's, it would grow the enclosing frame by two slots
        // that nothing writes.
        let local = Plan::build(&fragment.body, &fragment.symbols, None, BodyKind::Plain);

        // Walk order, recovered from the local numbering rather than from
        // iterating the map, because a `HashMap`'s order varies run to run and
        // the enclosing frame's slots would then be allocated in a different
        // order each time. Nothing observable depends on that order today,
        // which is the reason to fix it now rather than after something does.
        let mut by_local: Vec<&[u8]> = vec![b""; local.len()];
        for (name, slot) in &local.names {
            by_local[*slot] = name;
        }
        let enclosing: Vec<usize> = by_local.iter().map(|name| self.slot_of(name)).collect();

        // **The same plan with every slot it names moved into the enclosing
        // frame**, which is what lets a fragment compile at all: a chunk's
        // `Op::Load` and `Op::Store` carry plan slots, and a fragment's own
        // numbering means nothing in the frame those ops write.
        let mut local = local;
        let compiled = Arc::get_mut(&mut local.shape).expect("a fragment owns its shape");
        compiled.names = compiled
            .names
            .iter()
            .map(|(name, slot)| (name.clone(), enclosing[*slot]))
            .collect();
        for entry in compiled.by_symbol.iter_mut() {
            *entry = entry.map(|local_slot| enclosing[local_slot]);
        }
        // Prepared writes use the same local numbering and must move with
        // the ordinary stores. Fall back to the template walk if a caller
        // slot cannot fit in the prepared op's u32 operand.
        compiled.literal_parses.retain_mut(|(_, writes)| {
            writes.iter_mut().all(|(slot, _)| {
                let local_slot = usize::cast_from(*slot);
                let Ok(enclosing_slot) = u32::try_from(enclosing[local_slot]) else {
                    return false;
                };
                *slot = enclosing_slot;
                true
            })
        });
        compiled.result_slot = compiled.result_slot.map(|slot| enclosing[slot]);
        compiled.sigl_slot = compiled.sigl_slot.map(|slot| enclosing[slot]);
        compiled.self_slot = compiled.self_slot.map(|slot| enclosing[slot]);
        compiled.super_slot = compiled.super_slot.map(|slot| enclosing[slot]);
        for entry in compiled.compounds.iter_mut().flatten() {
            entry.stem_at = None;
            for tail in entry.tails.iter_mut() {
                if let TailPiece::Variable { at, .. } = tail {
                    *at = None;
                }
            }
        }

        local
    }
}

/// Whether a call names the `TRACE()` builtin, which sets the running
/// activation's own `TRACE` setting where every other call cannot.
fn names_trace(name: &[u8]) -> bool {
    name.eq_ignore_ascii_case(b"TRACE")
}

#[cfg(test)]
mod tests;
