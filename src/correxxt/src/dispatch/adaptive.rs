//! Speculative execution of short, pure method bodies. All reads borrow
//! values already rooted by the caller or by a live object. No operation
//! can allocate a Rexx object, run user code, or change a variable. A miss
//! therefore starts the original method at its ordinary entry point.
use super::*;
use crate::ir::lower::{self, REGISTERS, Recipe, Step};
use crate::plan::Plan;
use correxxt_parse::DirectiveKind;
use std::cell::OnceCell;

mod primitive;
#[cfg(test)]
mod stress;

/// Count resolved entries across callers. Sample only the end of warmup.
/// A window with no compatible call delays the attempt by another warmup,
/// so permanently unsuitable calls pay only the counter on most entries.
const THRESHOLD: u8 = 128;
const SAMPLE: u8 = 8;

/// The feedback shares the cold counter's space and holds no object handles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Warmup {
    entries: u8,
    shape: Shape,
    seen_compatible: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shape {
    #[default]
    Unknown,
    Observed(u8),
    /// Lowering succeeded but the caller supplied a different argument
    /// count. Remember the required count to avoid lowering again in vain.
    Required(u8),
}

const _: () = assert!(size_of::<Warmup>() <= size_of::<u32>());

impl Warmup {
    /// Keep a compatible observation across the window, even if the next
    /// caller supplies a different shape. Lower only once at its end.
    #[cold]
    #[inline(never)]
    fn sample(&mut self, args: &[Option<ObjRef>]) -> Option<u8> {
        if let Ok(n) = u8::try_from(args.len())
            && args.len() <= lower::MAX_ARGS
            && args.iter().all(Option::is_some)
            && match self.shape {
                Shape::Unknown => true,
                Shape::Observed(count) | Shape::Required(count) => count == n,
            }
        {
            if self.shape == Shape::Unknown {
                self.shape = Shape::Observed(n);
            }
            self.seen_compatible = true;
        }
        if self.entries != THRESHOLD {
            return None;
        }
        if self.seen_compatible {
            return match self.shape {
                Shape::Observed(count) | Shape::Required(count) => Some(count),
                Shape::Unknown => unreachable!("a compatible observation has a count"),
            };
        }
        self.entries = 0;
        if matches!(self.shape, Shape::Observed(_)) {
            self.shape = Shape::Unknown;
        }
        None
    }
}

/// Kept with the interpreter's plan, never in the shared code.
#[derive(Default)]
pub(crate) struct Site {
    warmup: Cell<Warmup>,
    active: OnceCell<Box<Hot>>,
}

impl std::fmt::Debug for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Site").field(&self.warmup.get()).finish()
    }
}

pub(super) struct Hot {
    key: BodyKey,
    recipe: Recipe,
    retry: Cell<u32>,
    misses: Cell<u32>,
}

impl Site {
    #[inline]
    pub(super) fn enter(
        &self,
        interp: &Interp,
        key: BodyKey,
        plan: &Plan,
        args: &[Option<ObjRef>],
    ) -> Option<&Hot> {
        if let Some(hot) = self.active.get() {
            let retry = hot.retry.get();
            if retry != 0 {
                hot.retry.set(retry - 1);
                return None;
            }
            return Some(hot);
        }
        let mut warmup = self.warmup.get();
        if warmup.entries == u8::MAX {
            return None;
        }
        warmup.entries += 1;
        if warmup.entries <= THRESHOLD - SAMPLE {
            self.warmup.set(warmup);
            return None;
        }
        let Some(arity) = warmup.sample(args) else {
            self.warmup.set(warmup);
            return None;
        };
        self.prepare(interp, key, plan, usize::from(arity))
    }

    #[inline(never)]
    fn prepare(&self, interp: &Interp, key: BodyKey, plan: &Plan, arity: usize) -> Option<&Hot> {
        // With no untraced chunk yet, try again after a fresh warmup.
        let Some(chunk) = plan.last_chunk(key, crate::trace::ChunkTrace::OFF) else {
            self.warmup.set(Warmup::default());
            return None;
        };
        // Discard the sample and stop counting for both accepted and
        // structurally rejected methods.
        self.warmup.set(Warmup {
            entries: u8::MAX,
            ..Warmup::default()
        });
        let program = interp.programs.get(key.program)?;
        let index = key.directive?;
        let DirectiveKind::Method(method) = &program.directives.get(index)?.kind else {
            return None;
        };
        if method.class_method || interp.options_of(key.program).is_some() {
            return None;
        }
        let recipe = lower::lower(method.body.as_deref()?, &program.symbols, chunk)?;
        if recipe.arity != arity {
            self.warmup.set(Warmup {
                shape: Shape::Required(u8::try_from(recipe.arity).ok()?),
                ..Warmup::default()
            });
            return None;
        }
        Some(self.active.get_or_init(|| {
            Box::new(Hot {
                key,
                recipe,
                retry: Cell::new(0),
                misses: Cell::new(0),
            })
        }))
    }
}

#[derive(Default)]
struct Cost {
    activations: u32,
    clauses: u32,
    #[cfg(test)]
    nested: u32,
    #[cfg(test)]
    yes: u32,
    #[cfg(test)]
    no: u32,
}

struct Call<'a> {
    receiver: ObjRef,
    scope: ObjRef,
    args: &'a [Option<ObjRef>],
}

impl Interp {
    #[inline(never)]
    pub(super) fn run_adaptive(
        &mut self,
        hot: &Hot,
        receiver: ObjRef,
        scope: ObjRef,
        args: &[Option<ObjRef>],
    ) -> Option<ObjRef> {
        #[cfg(feature = "ir-view")]
        if self.stepping() {
            return None;
        }
        if self.security_armed
            || !self.leaf_is_quiet(hot.key.program, LeafReturn::Empty)
            || self.nesting_depth() + 2 >= MAX_ACTIVATION_DEPTH
            || self.clause_countdown <= hot.recipe.clauses
        {
            return None;
        }
        let mut cost = Cost::default();
        let call = Call {
            receiver,
            scope,
            args,
        };
        let Some(result) = self.try_recipe(hot, call, &mut cost, true) else {
            // A syntactically eligible send may always dispatch to arbitrary
            // code. Probe occasionally so a changed target can recover.
            let misses = hot.misses.get().saturating_add(1);
            hot.misses.set(misses);
            if misses >= 4 {
                hot.retry.set(1 << misses.min(12));
            }
            return None;
        };
        if cost.clauses >= self.clause_countdown
            || self.timer.requests().pending(crate::timer::HALT)
        {
            return None;
        }
        // Commit only after every guard has passed. No skipped clause can
        // reach a deadline, a switch, or a request poll.
        self.clause_countdown -= cost.clauses;
        for _ in 0..cost.activations {
            self.next_activation_id();
        }
        self.shared_key_for = None;
        #[cfg(test)]
        tests::BRANCHES.with(|counts| {
            let mut total = counts.get();
            // A straight-line caller can only record its callee's branches.
            let own = hot
                .recipe
                .ops
                .iter()
                .any(|op| matches!(op, Step::Branch { .. }));
            let (yes, no) = &mut total[usize::from(own)];
            *yes += cost.yes;
            *no += cost.no;
            counts.set(total);
        });
        #[cfg(test)]
        if cost.nested != 0 {
            tests::COMPOSED.with(|hits| hits.set(hits.get() + 1));
        }
        hot.misses.set(0);
        Some(result)
    }

    fn try_recipe(
        &mut self,
        hot: &Hot,
        call: Call<'_>,
        cost: &mut Cost,
        outer: bool,
    ) -> Option<ObjRef> {
        let recipe = &hot.recipe;
        if call.args.len() != recipe.arity || call.args.iter().any(Option::is_none) {
            return None;
        }
        let mut regs = [ObjRef::NIL; REGISTERS];
        let mut steps = recipe.ops.iter();
        let mut result = recipe.result;
        while let Some(step) = steps.next() {
            let (dst, value) = match *step {
                Step::Class { dst, site } => {
                    let memo = recipe.chunk.environment_site(usize::try_from(site).ok()?)?;
                    (dst, self.adaptive_class(hot.key.program, memo)?)
                }
                Step::Not { dst, src } => {
                    let value = crate::eval::truth_without_conversion(regs[usize::from(src)])?;
                    (dst, crate::eval::logical(!value))
                }
                Step::Branch { src, otherwise } => {
                    if crate::eval::truth_without_conversion(regs[usize::from(src)])? {
                        cost.clauses += 1;
                        #[cfg(test)]
                        {
                            cost.yes += 1;
                        }
                    } else {
                        #[cfg(test)]
                        {
                            cost.no += 1;
                        }
                        steps = recipe.ops.get(usize::from(otherwise)..)?.iter();
                    }
                    continue;
                }
                Step::Answer { src } => {
                    result = usize::from(src);
                    break;
                }
                Step::Decline => return None,
                Step::Receiver { dst } => (dst, call.receiver),
                Step::Arg { dst, index } => (dst, call.args[usize::from(index)]?),
                Step::Literal { dst, value } => (dst, value),
                Step::Field { dst, name } => {
                    if self.heap.is_class(call.receiver) {
                        return None;
                    }
                    let program = self.programs.get(hot.key.program)?;
                    let fields = self.pools_of(call.receiver)?;
                    (
                        dst,
                        fields.get(call.scope, program.symbols.name(name).as_bytes())?,
                    )
                }
                Step::Binary { dst, op, lhs, rhs } => (
                    dst,
                    primitive::binary(self, op, regs[usize::from(lhs)], regs[usize::from(rhs)])?,
                ),
                Step::Send {
                    dst,
                    site,
                    recv,
                    args,
                    argc,
                } => {
                    let mut passed = [None; lower::MAX_ARGS];
                    let passed = &mut passed[..usize::from(argc)];
                    for (arg, from) in passed.iter_mut().zip(args) {
                        *arg = Some(regs[usize::from(from)]);
                    }
                    let sender = recipe.chunk.send_site(site)?;
                    let value =
                        self.try_nested(sender, regs[usize::from(recv)], passed, cost, outer)?;
                    (dst, value)
                }
            };
            regs[usize::from(dst)] = value;
        }
        cost.activations += 1;
        cost.clauses += recipe.clauses;
        Some(regs[result])
    }

    /// Reuse the actual send site's memo. A changed receiver, class epoch
    /// or method table must resolve again before we can use the result.
    #[inline(never)]
    fn try_nested(
        &mut self,
        (name, memo): (&[u8], &Cell<Option<SendMemo>>),
        receiver: ObjRef,
        args: &[Option<ObjRef>],
        cost: &mut Cost,
        outer: bool,
    ) -> Option<ObjRef> {
        let here = 0u8;
        if self.primitive_stack_exhausted(&raw const here)
            || self.own_lookup(receiver, name, None).is_some()
        {
            return None;
        }
        let behaviour = self.receiver_behaviour(receiver).ok()?;
        let (resolution, target) = self.lookup_memoized(behaviour, name, memo)?;
        // The outer guard excluded a security manager, so clearing this
        // send cannot run a callback or alter the dispatch decision. Use the
        // common send chokepoint; a checked send would change this scope to
        // OfReceiver, and an answered send would decline the invocation.
        let Ok((_, SuperScope::Known(None))) = self
            .clear_send(
                receiver,
                name,
                args,
                resolution.method,
                SuperScope::Known(None),
            )
            .ok()?
        else {
            return None;
        };
        #[cfg(test)]
        {
            cost.nested += 1;
        }
        match target {
            MemoTarget::Native(entry) if !entry.borrowed => {
                primitive::send(self, name, receiver, args)
            }
            MemoTarget::Accessor(generated)
                if generated.kind == crate::GeneratedKind::Getter
                    && args.is_empty()
                    && !self.heap.is_class(receiver) =>
            {
                let resolved = self
                    .check_other_library_scope(
                        &Invocable::Generated(generated),
                        resolution,
                        receiver,
                    )
                    .ok()?;
                self.with_accessor_variable(generated, |interp, variable| {
                    if variable.contains(&b'.') {
                        return Ok(None);
                    }
                    Ok(interp
                        .pools_of(receiver)
                        .and_then(|p| p.get(resolved.scope, variable)))
                })
                .ok()?
            }
            MemoTarget::Rexx(body) if outer => {
                let installed = body.installed;
                if self.options_of(installed.program).is_some()
                    || self
                        .check_library_scope(
                            installed.program,
                            installed.directive,
                            resolution.scope,
                            receiver,
                        )
                        .ok()?
                        .is_some()
                {
                    return None;
                }
                if let Some(LeafReturn::Constant(value)) = body.leaf {
                    cost.activations += 1;
                    cost.clauses += 1;
                    return Some(value);
                }
                let key = BodyKey {
                    program: installed.program,
                    directive: Some(installed.directive),
                };
                let plan = self.plans.get(&key).cloned()?;
                let inner = plan.adaptive.active.get()?;
                let call = Call {
                    receiver,
                    scope: resolution.scope,
                    args,
                };
                self.try_recipe(inner, call, cost, false)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    thread_local! {
        pub(super) static BRANCHES: Cell<[(u32, u32); 2]> = const { Cell::new([(0, 0); 2]) };
        pub(super) static COMPOSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn nested_branches_commit_only_the_selected_return() {
        BRANCHES.with(|counts| counts.set([(0, 0); 2]));
        let result = crate::execute(
            "/branches.rex",
            br#"
o = .reader~new
do i = 1 to 800
  if \o~at('abc',2,'b') then exit 1
  if \o~at('abc',4,'eof') then exit 2
end
say o~at('xy',1,'x') o~at('',1,'eof')
signal on syntax name caught
say o~at('x',0,'x')
exit 3
caught:
say 'caught'
exit
::class reader
::method at
  use arg s, i, c
  return self~peek(s,i) == c
::method peek
  use strict arg s, i
  if i > s~length then return 'eof'
  return s~subchar(i)
"#
            .to_vec(),
            false,
            crate::Invocation::none(),
        );
        assert_eq!(result.stdout, b"1 1\ncaught\n", "{result:?}");
        let (yes, no) = BRANCHES.with(Cell::get)[0];
        assert!(yes > 600 && no > 600, "{yes} true, {no} false");
    }

    #[test]
    fn operator_entry_observes_class_replacement() {
        BRANCHES.with(|counts| counts.set([(0, 0); 2]));
        let result = crate::execute(
            "/operator.rex",
            br#"
o = .token~new
o~tag = 'B'
do 800
  if o \< 'ABC' then exit 1
end
say (o \< 'ABC') (o \< 'xyz')
.context~package~addClass('STRING', .Array)
say (o \< 'ABC')
exit
::class token
::attribute tag
::method '\<'
  use strict arg choices
  if choices~isA(.String) then return \choices~contains(self~tag)
  return 17
"#
            .to_vec(),
            false,
            crate::Invocation::none(),
        );
        assert_eq!(result.stdout, b"0 1\n17\n", "{result:?}");
        assert!(BRANCHES.with(Cell::get)[1].0 > 600);
    }

    /// A running activation keeps its previous manager. Enter a fresh
    /// routine after installation, so removing the speculative security
    /// guard would run the real METHOD checkpoint twice.
    #[test]
    fn a_hot_nested_protected_send_asks_an_installed_manager_once() {
        let before = COMPOSED.with(Cell::get);
        let result = crate::execute(
            "/protected.rex",
            br#"
o = .probe~new
do 1000
  if o~wrap(1) \== 2 then exit 1
end
mgr = .audit~new
.context~package~setSecurityManager(mgr)
call managed o, mgr
exit
::routine managed
  use arg o, mgr
  say o~wrap(1) mgr~count
  mgr~replacing = .true
  say o~wrap(1) mgr~count
::class probe
::method wrap
  use strict arg x
  return self~inner(x)
::method inner protected
  use strict arg x
  return x + 1
::class audit
::attribute count get
::attribute replacing
::method init
  expose count replacing
  count = 0
  replacing = .false
::method method
  expose count replacing
  use arg info
  count += 1
  if \replacing then return 0
  info~result = 77
  return 1
::method unknown
  return 0
"#
            .to_vec(),
            false,
            crate::Invocation::none(),
        );
        assert_eq!(result.exit_code, 0, "{result:?}");
        assert_eq!(result.stdout, b"2 1\n77 2\n");
        assert!(COMPOSED.with(Cell::get) - before > 700);
    }

    #[test]
    fn a_composed_call_rechecks_the_current_receiver_and_method() {
        let before = COMPOSED.with(std::cell::Cell::get);
        let result = crate::execute(
            "/composed.rex",
            br#"
o = .adder~new
o~set(1)
do i = 1 to 1000
  if o~wrap(i) \== i + 1 then exit 1
end
o~set(42)
say o~wrap(1)
o~replace
say o~wrap(1)
o~restore
say o~wrap(1)
.adder~define("ADD", "return 100")
say o~wrap(1)
exit
::class adder
::method replace
  self~setMethod("ADD", "return 77")
::method restore
  self~unsetMethod("ADD")
::method set
  expose delta
  use arg delta
::method add
  expose delta
  use strict arg x
  return x + delta
::method wrap
  use arg x
  return self~add(x)
"#
            .to_vec(),
            false,
            crate::Invocation::none(),
        );
        assert_eq!(result.exit_code, 0, "{result:?}");
        assert_eq!(result.stdout, b"43\n77\n43\n100\n");
        assert!(COMPOSED.with(std::cell::Cell::get) - before > 700);
    }
}
