//! `Raised`: the payload of a real Rexx condition.

use crate::Loud;
use correxxt_core::{Bytes, ObjRef};
use correxxt_num::{ArithError, FormatError};
use correxxt_parse::{ParseError, ProgramSource};
use std::borrow::Cow;
use std::rc::Rc;

/// Which activations may trap one raise, walking outward from the one that
/// raised it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Search {
    /// From the activation that raised, outward level by level. Every
    /// ordinary condition (`say 1/0`, an unset variable under `SIGNAL ON
    /// NOVALUE`), and `RAISE SYNTAX ... RETURN`.
    #[default]
    Here,
    /// From the **caller** of the activation that raised, outward -- the
    /// raising activation's own (inherited) trap is skipped.
    Caller,
    /// The first activation that is not an internal call, then outward from
    /// there; every internal call it unwinds through first skips its own trap
    /// check.
    Top,
    /// The caller of the first activation that is not an internal call,
    /// then outward: a tail-less or `EXIT` `RAISE` of a condition other than
    /// `SYNTAX`.
    AboveTop,
    /// No activation at all may trap this -- it is already the condition's
    /// default action, on its way to the report.
    Nobody,
}

/// How one raise in flight must be delivered, beside the payload it carries.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Delivery {
    pub(crate) search: Search,
    /// Render the major line as `Error 42:  ...` rather than
    /// `Error 42 running <path> line 8:  ...`.
    pub(crate) positionless: bool,
    /// A raise the native boundary makes for itself. Reported at the sending
    /// clause, measured at r13346: `Error 88 running <program> line <n>`.
    pub(crate) lineless: bool,
    /// Name `REXX` in place of the program's path, for a raise that is not
    /// [`Delivery::lineless`].
    pub(crate) internal_package: bool,
    /// A condition held while its `CALL ON` trap was delayed and released
    /// by a `SIGNAL ON`: trapped with the object it was raised with, which
    /// `Activity::reraised_object` carries.
    pub(crate) held: bool,
    /// The CATCH-era marks of this raise, one byte so the error payload stays
    /// small ([`Marks`]).
    pub(crate) marks: Marks,
}

/// The marks a raise carries on its way out of guarded blocks and levels.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Marks(u8);

impl Marks {
    const UNCAUGHT_REPORT: u8 = 1;
    const CLAIMED: u8 = 2;
    const THROWN: u8 = 4;
    const STOPPED_CLAUSE: u8 = 8;
    const CAME_BACK: u8 = 16;
    const RAISE_OWNED: u8 = 32;
    const PASSES_TRAPS: u8 = 64;
    const UNREAD_TEXT: u8 = 128;

    /// It is the error of reading the string of an `INTERPRET`, which an EXIT
    /// typed at the clause's stop goes before
    /// (`r[env.debugging.input.transfer.interpret.error]`).
    pub(crate) fn unread_text(self) -> bool {
        self.0 & Self::UNREAD_TEXT != 0
    }

    pub(crate) fn set_unread_text(&mut self) {
        self.0 |= Self::UNREAD_TEXT;
    }

    pub(crate) fn clear_unread_text(&mut self) {
        self.0 &= !Self::UNREAD_TEXT;
    }

    /// A `THROW` raised it, or `THROW PROPAGATE` passed it on: it travels
    /// from level to level until a CATCH clause or a `SIGNAL ON` trap takes
    /// it (`r[instr.throw.propagation]`).
    pub(crate) fn thrown(self) -> bool {
        self.0 & Self::THROWN != 0
    }

    pub(crate) fn set_thrown(&mut self, thrown: bool) {
        if thrown {
            self.0 |= Self::THROWN;
        } else {
            self.0 &= !Self::THROWN;
        }
    }

    /// The report of an untrapped `HALT` or `NOMETHOD` that a `RAISE` with no
    /// `RETURN` raised in an internal routine or an `INTERPRET`: while its
    /// search is [`Search::Top`], the CATCH clauses of the `INTERPRET` text it
    /// leaves do not take it; those of the activation's own code and its
    /// traps do (`r[instr.catch.covers]`).
    pub(crate) fn uncaught_report(self) -> bool {
        self.0 & Self::UNCAUGHT_REPORT != 0
    }

    pub(crate) fn set_uncaught_report(&mut self) {
        self.0 |= Self::UNCAUGHT_REPORT;
    }

    /// The report of an untrapped `HALT` or `NOMETHOD` that a line typed at
    /// a pause raised at the clause where the code is stopped, on its way to
    /// the first FINALLY clause it leaves: no trap takes it before that
    /// clause has run, so the clause runs with the traps on
    /// (`r[env.debugging.input.raise]`).
    pub(crate) fn stopped_clause(self) -> bool {
        self.0 & Self::STOPPED_CLAUSE != 0
    }

    pub(crate) fn set_stopped_clause(&mut self) {
        self.0 |= Self::STOPPED_CLAUSE;
    }

    pub(crate) fn clear_stopped_clause(&mut self) {
        self.0 &= !Self::STOPPED_CLAUSE;
    }

    /// It left a level of Rexx code below the one it is unwinding now: an
    /// internal routine, an `INTERPRET` string, a `CALL ON` handler, or a
    /// method or routine of its own. A stream table's close error does not
    /// replace such an error (`r[env.security.stream.close.kept]`), unless it is
    /// also [`Marks::raise_owned`].
    pub(crate) fn came_back(self) -> bool {
        self.0 & Self::CAME_BACK != 0
    }

    pub(crate) fn set_came_back(&mut self) {
        self.0 |= Self::CAME_BACK;
    }

    /// It left a `RAISE` clause with neither `PROPAGATE` nor `RETURN`, an
    /// `EXIT` one included, in the code of the method or program it is
    /// unwinding through -- the
    /// `SYNTAX` condition that clause raised, or the error of a `CALL ON`
    /// handler that clause ran -- and has not yet left that method or program. Such an
    /// error counts as raised in the method or program itself, and a close
    /// error replaces it.
    pub(crate) fn raise_owned(self) -> bool {
        self.0 & Self::RAISE_OWNED != 0
    }

    pub(crate) fn set_raise_owned(&mut self, owned: bool) {
        if owned {
            self.0 |= Self::RAISE_OWNED;
        } else {
            self.0 &= !Self::RAISE_OWNED;
        }
    }

    /// The raising activation's `SIGNAL ON` trap took it on its way out of
    /// a block with a FINALLY clause, and is off until the clauses have run
    /// (`ClaimedTrap`).
    pub(crate) fn claimed(self) -> bool {
        self.0 & Self::CLAIMED != 0
    }

    pub(crate) fn set_claimed(&mut self, claimed: bool) {
        if claimed {
            self.0 |= Self::CLAIMED;
        } else {
            self.0 &= !Self::CLAIMED;
        }
    }

    /// A CATCH clause of a caller took it where it was raised, and it is on
    /// its way there: no trap of the internal routines it leaves takes it
    /// (`r[instr.catch.precedence.callers]`). A FINALLY clause it meets ends that.
    pub(crate) fn passes_traps(self) -> bool {
        self.0 & Self::PASSES_TRAPS != 0
    }

    pub(crate) fn set_passes_traps(&mut self, passes: bool) {
        if passes {
            self.0 |= Self::PASSES_TRAPS;
        } else {
            self.0 &= !Self::PASSES_TRAPS;
        }
    }
}

/// One value a catalogue message interpolates: **bytes, not text**.
type Substitution = Vec<u8>;

/// The substitutions a sibling crate's error carries, as bytes.
pub(crate) fn into_substitutions(values: Vec<String>) -> Vec<Substitution> {
    values.into_iter().map(String::into_bytes).collect()
}

/// A real Rexx condition raised during evaluation.
#[derive(Clone, Debug)]
pub(crate) struct Raised {
    /// The condition name a trapped Rexx program would see from
    /// `condition('c')`, and the exact bytes an activation's trap table is
    /// keyed by (`Activation::traps`). It is carried as a field rather than
    /// hardcoded at each call site because `NOVALUE` and `RAISE` set it to
    /// something else.
    pub(crate) condition: Cow<'static, str>,
    pub(crate) number: u16,
    pub(crate) sub: u16,
    /// What few conditions carry, boxed to keep this error payload small.
    pub(crate) rare: Option<Box<RaisedRare>>,
    /// What `&1`, `&2`, ... in this error's catalogue entry stand for.
    pub(crate) additional: Vec<Substitution>,
    /// What a trapping handler reads back from `RC`, or `None` to leave `RC`
    /// alone.
    /// ```text
    /// signal on syntax  ; say 1/0            -> handler sees RC = 42
    /// signal on syntax  ; raise syntax 40.4  -> handler sees RC = 40  (not 40.4)
    /// signal on novalue ; say zunset         -> handler sees RC = RC  (untouched)
    /// ```
    pub(crate) rc: Option<Vec<u8>>,
    /// `RAISE ... DESCRIPTION expr`'s rendered value, which a trapping
    /// handler reads back through `CONDITION('D')`.
    pub(crate) description: Option<Vec<u8>>,
    /// Whether the condition object carries a `RESULT` entry, which **only a
    /// command's condition does** -- measured, a failing command's directory
    /// carries `RESULT` beside `RC` while `raise error 5` carries `RC` alone,
    /// though both set `rc`. A flag and not a second value because the two
    /// are always the same bytes: `RC` 3 with `RESULT` 3, `RC` 127 with
    /// `RESULT` 127. Storing it twice also grew `Raised` past the width
    /// `clippy::result_large_err` allows.
    pub(crate) result_is_rc: bool,
    /// The line the raise happened on, captured **at the raise** because the
    /// activation it belongs to may be gone by the time a trap takes it: a
    /// `RAISE ... RETURN` inside a routine unwinds before a `SIGNAL ON` handler
    /// runs, and the innermost frame left on the stack is then the caller's. It
    /// is 4 there where the caller's own clause is 2. `0` means "not captured",
    /// and the condition object falls back to the innermost frame's own line.
    pub(crate) position: u32,
    pub(crate) delivery: Delivery,
}

/// The parts of a [`Raised`] that few conditions have.
#[derive(Clone, Debug, Default)]
pub(crate) struct RaisedRare {
    /// The supplied `CODE` spelling from `RaiseConditionObject`.
    pub(crate) original_code: Option<Bytes>,
    /// The return code of an `ERROR` or `FAILURE` where it is an object that
    /// is not a string, which a CATCH clause compares as it is
    /// (`r[instr.catch.code.object]`); [`Raised::rc`] then has its string
    /// value, or nothing. What roots it is what roots the `RC` of the
    /// condition object to be: [`Activity::pending_rc`] from the raise, the
    /// condition object once one is built.
    ///
    /// [`Activity::pending_rc`]: crate::activity::Activity::pending_rc
    pub(crate) rc_object: Option<ObjRef>,
}

/// Which of the two grouped digit notations a validation error is about.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notation {
    Hex,
    Binary,
}

impl Raised {
    /// [`RaisedRare::rc_object`].
    pub(crate) fn rc_object(&self) -> Option<ObjRef> {
        self.rare.as_ref().and_then(|rare| rare.rc_object)
    }

    /// Sets [`RaisedRare::rc_object`].
    pub(crate) fn set_rc_object(&mut self, rc_object: Option<ObjRef>) {
        match (&mut self.rare, rc_object) {
            (Some(rare), _) => rare.rc_object = rc_object,
            (None, None) => {}
            (rare @ None, Some(_)) => {
                *rare = Some(Box::new(RaisedRare {
                    rc_object,
                    ..RaisedRare::default()
                }));
            }
        }
    }

    /// The `SYNTAX` condition `msg` names, with exactly its catalogue's
    /// inserts.
    pub(crate) fn raise<const N: usize>(
        msg: correxxt_inventory::errors::Msg<N>,
        inserts: [Substitution; N],
    ) -> Raised {
        let (number, sub) = msg.code();
        Raised::syntax(number, sub, Vec::from(inserts))
    }

    /// A `SYNTAX` condition with an ordinary delivery -- the shape every
    /// raiser outside `RAISE` itself has. The interpreter never raises a
    /// subcode 900 (`r[cond.errors.no-900]`); a code a program names goes
    /// through [`Raised::syntax_named`].
    pub(crate) fn syntax(number: u16, sub: u16, additional: Vec<Substitution>) -> Raised {
        debug_assert_ne!(
            sub, 900,
            "the interpreter raised {number}.900 (r[cond.errors.no-900])"
        );
        Raised::syntax_named(number, sub, additional)
    }

    /// [`Raised::syntax`] for a code a program names, as `RAISE`, `THROW` and
    /// the raising calls of the API do: any code with a message, 900
    /// subcodes included.
    pub(crate) fn syntax_named(number: u16, sub: u16, additional: Vec<Substitution>) -> Raised {
        Raised {
            condition: Cow::Borrowed("SYNTAX"),
            number,
            sub,
            rare: None,
            additional,
            rc: Some(number.to_string().into_bytes()),
            description: None,
            result_is_rc: false,
            position: 0,
            delivery: Delivery::default(),
        }
    }

    /// A condition that is not `SYNTAX`, carrying no catalogue entry.
    pub(crate) fn condition(name: Cow<'static, str>) -> Raised {
        Raised {
            condition: name,
            number: 0,
            sub: 0,
            rare: None,
            additional: Vec::new(),
            rc: None,
            description: None,
            result_is_rc: false,
            position: 0,
            delivery: Delivery::default(),
        }
    }

    /// 4.1, `HALT`'s own untrapped default action, measured at rc 252 for `raise halt` with no trap
    /// enabled, and measured *again* with `signal on halt` enabled in the
    /// same (top-level) activation -- the tail-less `RAISE` terminates that
    /// activation before its own trap can see the condition, so the trap
    /// does not fire.
    pub(crate) fn halt() -> Raised {
        // It is reported as a SYNTAX error of the raising level, which a
        // `SIGNAL ON SYNTAX` there traps. The `(4, 1)` catalogue entry's `&1`
        // is the condition's own name.
        Raised::syntax(4, 1, vec![b"HALT".to_vec()])
    }

    /// Whether this travels outward from level to level until a trap takes
    /// it, as a `SYNTAX` condition and a thrown one do.
    pub(crate) fn travels(&self) -> bool {
        self.condition == "SYNTAX" || self.delivery.marks.thrown()
    }

    /// What an untrapped condition is reported as once no level is left to
    /// take it: a thrown condition other than `SYNTAX` is 4.1, or 4.901 with
    /// its description (`r[instr.throw.untrapped]`); anything else is itself.
    pub(crate) fn uncaught(&self) -> Cow<'_, Raised> {
        if self.condition == "SYNTAX" || !self.delivery.marks.thrown() {
            return Cow::Borrowed(self);
        }
        let name = self.condition.as_bytes().to_vec();
        let mut report = match self.description.as_deref() {
            Some(description) if !description.is_empty() => {
                Raised::syntax(4, 901, vec![name, description.to_vec()])
            }
            _ => Raised::syntax(4, 1, vec![name]),
        };
        report.position = self.position;
        report.delivery = self.delivery;
        Cow::Owned(report)
    }

    /// 41.1, raised when arithmetic meets an operand that is not a number.
    /// `value` is the operand's own text, verbatim -- measured, `say 'abc' + 1`
    /// carries `abc` as its item, the operand as it renders, not upcased
    /// or otherwise transformed.
    pub(crate) fn nonnumeric(value: &[u8]) -> Raised {
        Raised::syntax(41, 1, vec![value.to_vec()])
    }

    /// 26.8: `**`'s right operand is not a whole number, **including not being
    /// a number at all**. So `2 ** 'x'` and `2 ** 2.5` both give 26.8 ("found
    /// \"x\""/"found \"2.5\""), while the identical failure on the *left*
    /// operand is the ordinary 41.1 (`'y' ** 2` is 41.1, `'y' ** 'x'` is still
    /// 41.1 -- the base is checked first). This is deliberately not routed
    /// through `nonnumeric`: the asymmetry between the two operands is the fact
    /// being reproduced, not an implementation shortcut. `found` is the
    /// exponent's own text; used when the exponent does not even parse as a
    /// number, so there is no `Number` for `correxxt-num`'s own
    /// `ArithError::PowerExponentNotWhole` to carry.
    pub(crate) fn power_exponent_not_whole(found: &[u8]) -> Raised {
        Raised::syntax(26, 8, vec![found.to_vec()])
    }

    /// 42.1: a power the pre-test refuses. The inserts are the base, `**`
    /// and the exponent, each operand as the program wrote it.
    pub(crate) fn power_overflow(base: &[u8], exponent: &[u8]) -> Raised {
        Raised::syntax(
            42,
            1,
            vec![base.to_vec(), b"**".to_vec(), exponent.to_vec()],
        )
    }

    /// 34.901: the prefix `\` operator's operand is not a logical value.
    /// A logical value is *exactly* the one-byte string `0` or `1`, no
    /// coercion -- this is a text check, never a numeric one, which is
    /// why the caller passes the operand's own rendered text rather than
    /// anything from `to_number`. Measured: `say \'abc'` gives 34.901,
    /// whose insert is `abc`.
    pub(crate) fn not_logical(found: &[u8]) -> Raised {
        Raised::syntax(34, 901, vec![found.to_vec()])
    }

    /// 34.903: a security manager answered a checkpoint with something other
    /// than `0` or `1` (the logical-value check).
    pub(crate) fn authorization_not_logical(found: &[u8]) -> Raised {
        Raised::syntax(34, 903, vec![found.to_vec()])
    }

    /// 11.1: "Insufficient control stack space" -- the activation limit
    /// (`MAX_ACTIVATION_DEPTH`) or a stack with too little left
    /// (`Interp::stack_exhausted`). No substitution: the parse-side 11.1
    /// (nested parentheses, r[expr.index.nesting]) carries none either.
    pub(crate) fn insufficient_stack() -> Raised {
        Raised::syntax(11, 1, Vec::new())
    }

    /// 34.6: one element of a comma-separated logical list
    /// (`NodeKind::Logical`, `if a, b then` and friends) is not a logical
    /// value. A distinct sub-number from `not_logical`'s 34.901, and
    /// deliberately not shared with it even though the underlying check is
    /// identical (exactly `0` or `1`, text not numeric) -- measured, `if 1,
    /// 'x' then` gives 34.6, a different message
    /// from `&`'s 34.901 for the identical bad value. `IF`/`WHEN`/`WHILE`/
    /// `UNTIL`'s own 34.1/34.2/34.3/34.4 are for when the *whole* condition
    /// is a single expression, not a list; a list has no instruction
    /// context to prefer one of those over 34.6, so 34.6 is
    /// `NodeKind::Logical`'s own answer regardless of which keyword built the
    /// list.
    pub(crate) fn logical_list_element(found: &[u8]) -> Raised {
        Raised::syntax(34, 6, vec![found.to_vec()])
    }

    /// 44.1: an internal routine reached through `NodeKind::Call`'s expression
    /// form (`f(...)`, `Op::CallArgs`) ran to completion without a
    /// value to hand back -- a bare `RETURN`: `say f(1)` into `f: return` gives
    /// rc 212 and
    /// ```text
    /// Error 44 running .../f.rex line 1:  <text of 44>
    /// Error 44.1:  <text of 44.1, naming F>
    /// ```
    pub(crate) fn no_data_returned(name: &[u8]) -> Raised {
        Raised::syntax(44, 1, vec![name.to_vec()])
    }

    /// 43.1: a named call matched no internal label, no builtin and no
    /// `::ROUTINE` of the running program. `name` is the target **as the
    /// call site spells it** -- upcased for a bare symbol, verbatim for a
    /// quoted literal or a `CALL (expr)` target.
    pub(crate) fn routine_not_found(name: &[u8]) -> Raised {
        Raised::syntax(43, 1, vec![name.to_vec()])
    }

    /// 43.902: a `ns:name(...)` or `CALL ns:name` whose namespace resolved and
    /// whose public routines do not hold `name`. Two substitutions, the
    /// routine name and the namespace, both upcased by the scanner.
    pub(crate) fn namespace_routine_not_found(name: &[u8], namespace: &[u8]) -> Raised {
        Raised::syntax(43, 902, vec![name.to_vec(), namespace.to_vec()])
    }

    /// 98.987: a namespace qualifier no `::REQUIRES ... NAMESPACE` of the
    /// running package registered. Two substitutions, the namespace and the
    /// **package's own path**.
    pub(crate) fn namespace_not_found(namespace: &[u8], package: &[u8]) -> Raised {
        Raised::syntax(98, 987, vec![namespace.to_vec(), package.to_vec()])
    }

    /// 98.905: a wait for a guard lock or a message whose chain of waits
    /// leads back to the waiting activity.
    pub(crate) fn deadlock() -> Raised {
        Raised::syntax(98, 905, Vec::new())
    }

    /// 98.988: a namespace that resolved and whose public classes do not hold
    /// the name. Two substitutions, the class name and the namespace.
    pub(crate) fn namespace_class_not_found(name: &[u8], namespace: &[u8]) -> Raised {
        Raised::syntax(98, 988, vec![name.to_vec(), namespace.to_vec()])
    }

    /// 90.998: a `::METHOD ... EXTERNAL 'LIBRARY REXX name'` whose entry
    /// point the `REXX` package does not export. `entry` is the name the
    /// directive resolved against -- its third word, or the method's own name
    /// upcased -- and the message quotes it as it was resolved.
    pub(crate) fn external_method_not_found(entry: &[u8]) -> Raised {
        Raised::syntax(90, 998, vec![entry.to_vec()])
    }

    /// 90.999: an `EXTERNAL` on a `::ROUTINE` whose procedure the library
    /// does not export. One substitution, the procedure as it was resolved.
    pub(crate) fn external_routine_not_found(entry: &[u8]) -> Raised {
        Raised::syntax(90, 999, vec![entry.to_vec()])
    }

    /// 98.903: a library name no shared object answered to, or one that
    /// answered and published no package entry. One substitution, the name as
    /// the directive spelled it.
    pub(crate) fn library_not_loaded(name: &[u8]) -> Raised {
        Raised::syntax(98, 903, vec![name.to_vec()])
    }

    /// 98.982: a package entry whose `requiredVersion` is above this
    /// interpreter's.
    pub(crate) fn library_version(name: &[u8]) -> Raised {
        Raised::syntax(98, 982, vec![name.to_vec()])
    }

    /// 88.901: an argument a native call's signature declares as required and
    /// that the send left out. `position` counts the arguments alone, which is
    /// what is reported.
    pub(crate) fn missing_native_argument(position: usize) -> Raised {
        let mut raised = Raised::syntax(88, 901, vec![position.to_string().into_bytes()]);
        // For example, `Error 88 running <path>: <text of 88>` with no line,
        // under the method's own traceback line.
        raised.delivery.lineless = true;
        raised
    }

    /// A native method's or routine's signature the boundary cannot honour:
    /// `number` is what `Failure::error_number` answers, 93968 for a method
    /// and 40918 for a routine. No substitutions. `before_call` is a
    /// parameter refused before the extension ran, reported against the
    /// declaring package with no line (measured, rc 163 and 216); a result
    /// word refused after it names the sending clause's line.
    pub(crate) fn incorrect_native_signature(number: u32, before_call: bool) -> Raised {
        let mut raised = if number == 40918 {
            Raised::syntax(40, 918, Vec::new())
        } else {
            debug_assert_eq!(number, 93968, "a signature refusal is 93.968 or 40.918");
            Raised::syntax(93, 968, Vec::new())
        };
        raised.delivery.lineless = before_call;
        raised
    }

    /// 88.922: more arguments than a `LIBRARY REXX` entry point's own
    /// signature declares.
    pub(crate) fn too_many_external_arguments(arity: usize) -> Raised {
        let mut raised = Raised::syntax(88, 922, vec![arity.to_string().into_bytes()]);
        raised.delivery.lineless = true;
        raised
    }

    /// [`Raised::too_many_external_arguments`] for a routine of an internal
    /// package, which names the package rather than the program.
    pub(crate) fn too_many_internal_arguments(arity: usize) -> Raised {
        let mut raised = Raised::too_many_external_arguments(arity);
        raised.delivery.internal_package = true;
        raised
    }

    /// 88.901 for a routine of an internal package: the package is named and
    /// no line is given, unlike the method form.
    pub(crate) fn missing_internal_argument(argument: &str) -> Raised {
        let mut raised = Raised::missing_named_argument(argument);
        raised.delivery.lineless = true;
        raised.delivery.internal_package = true;
        raised
    }

    /// 98.909: a `::CLASS` directive naming a `SUBCLASS` or an `INHERIT`
    /// target no name resolves to. One substitution, the target's upcased
    /// spelling.
    pub(crate) fn class_not_found(name: &[u8]) -> Raised {
        Raised::syntax(98, 909, vec![name.to_vec()])
    }

    /// 99.949: a `::CLASS` directive naming a target whose name resolves to
    /// an object that is not a class. One substitution, the target's upcased
    /// spelling.
    pub(crate) fn not_a_valid_class(name: &[u8]) -> Raised {
        Raised::syntax(99, 949, vec![name.to_vec()])
    }

    /// 98.908: a `::CLASS` directive naming a `METACLASS` target no name
    /// resolves to. One substitution, the target's upcased spelling.
    pub(crate) fn metaclass_not_found(name: &[u8]) -> Raised {
        Raised::syntax(98, 908, vec![name.to_vec()])
    }

    /// 99.927: a `METACLASS` target that resolves to a class which is not a
    /// metaclass, or a metaclass whose `NEW` answers something other than a
    /// class. One substitution, the metaclass's `~defaultName`.
    pub(crate) fn bad_metaclass(metaclass: &[u8]) -> Raised {
        Raised::syntax(99, 927, vec![metaclass.to_vec()])
    }

    /// 98.990: `::CLASS ... ABSTRACT` on a class that is a metaclass. One
    /// substitution, the class's own `~id`, and the message quotes nothing
    /// around it.
    pub(crate) fn abstract_metaclass(id: &[u8]) -> Raised {
        Raised::syntax(98, 990, vec![id.to_vec()])
    }

    /// 88.916: an option argument that is not one of the values the method
    /// takes -- `Error_Invalid_argument_list`. It substitutes the argument's
    /// position, the values it may take (already quoted, as the caller writes
    /// them), and the value found.
    pub(crate) fn not_one_of(position: usize, values: &[u8], found: &[u8]) -> Raised {
        Raised::syntax(
            88,
            916,
            vec![
                position.to_string().into_bytes(),
                values.to_vec(),
                found.to_vec(),
            ],
        )
    }

    /// 98.991: `run`, `setMethod` or `unsetMethod` sent from somewhere not
    /// allowed. One substitution, the method's own name.
    pub(crate) fn restricted_method(name: &[u8]) -> Raised {
        Raised::syntax(98, 991, vec![name.to_vec()])
    }

    /// 98.989: `~new` on an `ABSTRACT` class. One substitution, the class's
    /// own `~id`, unquoted.
    pub(crate) fn abstract_class(id: &[u8]) -> Raised {
        Raised::syntax(98, 989, vec![id.to_vec()])
    }

    /// 98.972: an arithmetic operand carrying more digits than the precision
    /// in force, under `::OPTIONS LOSTDIGITS SYNTAX`. One substitution, the
    /// operand's own string value. From a command handler's condition
    /// (`command.rs`'s `escalated`), the condition's description instead.
    pub(crate) fn lostdigits(operand: &[u8]) -> Raised {
        Raised::syntax(98, 972, vec![operand.to_vec()])
    }

    /// 98.942: an `INHERIT` target that is not a `MIXINCLASS`. One
    /// substitution, the target's `~defaultName`.
    pub(crate) fn inherit_needs_a_mixinclass(mixin: &[u8]) -> Raised {
        Raised::syntax(98, 942, vec![mixin.to_vec()])
    }

    /// 98.943: an `INHERIT` target whose base class the inheriting class does
    /// not already have in scope. Three substitutions: the inheriting class,
    /// the mixin, and the mixin's base class, each a `~defaultName`.
    pub(crate) fn inherit_base_class(class: &[u8], mixin: &[u8], base: &[u8]) -> Raised {
        Raised::syntax(98, 943, vec![class.to_vec(), mixin.to_vec(), base.to_vec()])
    }

    /// 98.944: an `INHERIT` target that is already part of the inheriting
    /// class's own hierarchy, in either direction. Two substitutions, the
    /// inheriting class's `~defaultName` and the mixin's.
    pub(crate) fn recursive_inherit(class: &[u8], mixin: &[u8]) -> Raised {
        Raised::syntax(98, 944, vec![class.to_vec(), mixin.to_vec()])
    }

    /// 98.945: a class named as an `~inherit` position or as an `~uninherit`
    /// target that the receiving class does not inherit. Two substitutions,
    /// the receiver's `~defaultName` and the named class's.
    pub(crate) fn not_inherited(class: &[u8], other: &[u8]) -> Raised {
        Raised::syntax(98, 945, vec![class.to_vec(), other.to_vec()])
    }

    /// 98.985: one of the five class mutators sent to a class the image
    /// itself defines. No substitutions -- the message names neither the
    /// class nor the method.
    pub(crate) fn rexx_defined_class() -> Raised {
        Raised::syntax(98, 985, Vec::new())
    }

    /// 98.915: a send, start or reply of a message object a start has already
    /// been sent to. No substitutions.
    pub(crate) fn message_reuse() -> Raised {
        Raised::syntax(98, 915, Vec::new())
    }

    /// 98.981: a `RexxContext` whose activation has ended. No substitutions.
    pub(crate) fn context_not_active() -> Raised {
        Raised::syntax(98, 981, Vec::new())
    }

    /// 98.984: `~addClass` or `~addPublicClass` sent to the package the
    /// primitive classes belong to. No substitutions.
    pub(crate) fn rexx_package_addition() -> Raised {
        Raised::syntax(98, 984, Vec::new())
    }

    /// 98.911: `::CLASS` directives whose declared targets cannot be put in
    /// an order. One substitution, the program's own path.
    pub(crate) fn cyclic_inheritance(path: &[u8]) -> Raised {
        Raised::syntax(98, 911, vec![path.to_vec()])
    }

    /// 43.901: a `::REQUIRES` whose name the four-route search did not find.
    /// One substitution, **the name as the directive wrote it** rather than
    /// anything the search built from it.
    pub(crate) fn requires_file_not_found(name: &[u8]) -> Raised {
        Raised::syntax(43, 901, vec![name.to_vec()])
    }

    /// 3.1: a file that resolved and then could not be read --
    /// `Method~newFile` and `Routine~newFile` naming one, and an external
    /// call whose target the search found.
    ///
    /// One substitution, and **which name it is depends on the caller**: the
    /// `newFile` forms pass the name as the program wrote it, where the call
    /// route passes the resolved absolute path, measured on a mode-000 file.
    pub(crate) fn executable_file_unreadable(name: &[u8]) -> Raised {
        Raised::syntax(3, 1, vec![name.to_vec()])
    }

    /// 99.917: `loadExternalMethod` or `loadExternalRoutine` given a
    /// descriptor that is not an external name specification. One
    /// substitution, the descriptor.
    pub(crate) fn bad_external_specification(descriptor: &[u8]) -> Raised {
        Raised::syntax(99, 917, vec![descriptor.to_vec()])
    }

    /// 98.952: a `::REQUIRES` naming a package whose own directives are still
    /// installing. One substitution, the **resolved** path.
    pub(crate) fn circular_requires(path: &[u8]) -> Raised {
        Raised::syntax(98, 952, vec![path.to_vec()])
    }

    /// 99.945: an `::ANNOTATE` named a target the accumulated package does
    /// not hold. `kind` is the keyword's own lower-case spelling and `name`
    /// the upcased target name, which is how
    /// `Error_Translation_missing_annotation_target` takes them: the kind as
    /// a bare string for `&1` and the name for `&2`, which the text quotes.
    pub(crate) fn missing_annotation_target(kind: &str, name: &[u8]) -> Raised {
        Raised::syntax(99, 945, vec![kind.as_bytes().to_vec(), name.to_vec()])
    }

    /// 16.1: `SIGNAL`/`SIGNAL VALUE` named a target that matches no label in
    /// the running activation's own body. `name` is the resolved target's
    /// own bytes -- already upcased for a bare symbol, verbatim for a quoted
    /// literal or a `SIGNAL VALUE` expression's rendered text.
    pub(crate) fn label_not_found(name: &[u8]) -> Raised {
        Raised::syntax(16, 1, vec![name.to_vec()])
    }

    /// 17.1: a `PROCEDURE` that is not the first instruction executed after
    /// an internal `CALL` or function invocation. No substitutions.
    pub(crate) fn procedure_out_of_place() -> Raised {
        Raised::syntax(17, 1, Vec::new())
    }

    /// 40.3: `USE STRICT ARG` with fewer arguments than it has targets
    /// without defaults. `routine` is the callee's own resolved name, upcased,
    /// and `minimum` counts the targets that must be supplied.
    pub(crate) fn not_enough_arguments(routine: &[u8], minimum: usize) -> Raised {
        Raised::syntax(
            40,
            3,
            vec![routine.to_vec(), minimum.to_string().into_bytes()],
        )
    }

    /// 40.4: `USE STRICT ARG` with more arguments than it has targets, and
    /// no trailing `...`.
    pub(crate) fn too_many_arguments(routine: &[u8], maximum: usize) -> Raised {
        Raised::syntax(
            40,
            4,
            vec![routine.to_vec(), maximum.to_string().into_bytes()],
        )
    }

    /// 40.5: a required argument was **omitted in place** rather than left
    /// off the end -- `substr('abc',,2)`. `routine` is the callee's own name,
    /// upcased, and `position` is 1-based.
    pub(crate) fn missing_argument(routine: &[u8], position: usize) -> Raised {
        Raised::syntax(
            40,
            5,
            vec![routine.to_vec(), position.to_string().into_bytes()],
        )
    }

    /// 40.12: a builtin argument that has to be a whole number is not one.
    /// `routine` is the builtin's own name as its table row spells it,
    /// `position` is 1-based **in the call's own argument list**, and `found`
    /// is the argument's own **rendered value**.
    /// ```text
    /// numeric digits 3 ; zz = 2 / 3 ; numeric digits 9 ; say left('ab', zz)
    /// ->  40.12  names LEFT, argument 2 and the value 0.667.
    /// ```
    pub(crate) fn argument_not_whole(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            12,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.23: a builtin's pad argument is not exactly one character.
    /// Substitutions as [`argument_not_whole`](Self::argument_not_whole)'s, and `found` is the
    /// rendered value for the same measured reason.
    pub(crate) fn argument_not_a_pad(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            23,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.26: an argument that must classify as a Rexx symbol (a valid
    /// variable name, a stem, a compound, or a numeric/literal constant)
    /// does not, or classifies as a constant while the call also supplies a
    /// new value for it. `routine` and `position` as [`argument_not_whole`]'s;
    /// `found` is the argument's **own bytes, verbatim -- never upcased**.
    /// ```text
    /// value('*')      Error 40.26, naming VALUE, argument 1 and the value `*`.
    /// value('5','x')  Error 40.26, naming VALUE, argument 1 and the value `5`.
    /// ```
    ///
    /// [`argument_not_whole`]: Self::argument_not_whole
    pub(crate) fn argument_not_a_symbol(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            26,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.927: a builtin's argument is a whole number outside the range
    /// that builtin takes. `minimum` and `maximum` are the bounds, and
    /// `found` is the converted value.
    pub(crate) fn argument_not_in_range(
        routine: &[u8],
        position: usize,
        minimum: i64,
        maximum: i64,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            927,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                minimum.to_string().into_bytes(),
                maximum.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.14: a builtin's argument converted to a whole number but is not
    /// strictly positive. Substituted as the same three slots -- routine,
    /// position, found -- as [`argument_not_whole`](Self::argument_not_whole)'s.
    pub(crate) fn argument_not_positive(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            14,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.11: a builtin's argument is not a number (`r[conv.method.number]`).
    /// The same three slots as [`Raised::argument_not_positive`].
    pub(crate) fn argument_not_a_number(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            11,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.34: `SOURCELINE`'s line number is past the end of the program.
    /// The message names the routine itself, so the only substitutions are
    /// the requested line and the program's own line count.
    pub(crate) fn sourceline_out_of_range(requested: &[u8], lines: usize) -> Raised {
        Raised::syntax(
            40,
            34,
            vec![requested.to_vec(), lines.to_string().into_bytes()],
        )
    }

    /// 40.903: a builtin's argument is outside the fixed range 0-99, which
    /// is the only range this catalogue entry can name -- the bounds are in
    /// the message text, not substituted.
    pub(crate) fn argument_out_of_range(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            903,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.926: ERRORTEXT's argument is neither a whole number nor an error
    /// code `nn.nnn` with an error number of 0-99 and a subcode of 0-999.
    pub(crate) fn argument_not_an_error_code(
        routine: &[u8],
        position: usize,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            926,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.912: a builtin's argument is neither a single-dimensional array nor a
    /// string. `found` is the object's own rendering.
    pub(crate) fn argument_not_an_array(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            912,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.904: a builtin's option argument is not one of the letters that
    /// builtin accepts. `valid` is substituted verbatim, so its own quoting
    /// is the caller's to supply.
    pub(crate) fn argument_not_in_list(
        routine: &[u8],
        position: usize,
        valid: &str,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            904,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                valid.as_bytes().to_vec(),
                found.to_vec(),
            ],
        )
    }

    /// 40.27: `STREAM`'s first argument is not a usable stream name, which
    /// measured is the empty string alone -- a blank answers `UNKNOWN` and
    /// every other reader takes an empty name as the default input or output
    /// rather than an error. 98.999: a `STREAM` input redirection whose file
    /// would not open. The substitutions are the qualified name and the
    /// `ERROR:n` the open answered.
    pub(crate) fn stream_not_readable(file: &[u8], answered: &[u8]) -> Raised {
        Raised::syntax(98, 999, vec![file.to_vec(), answered.to_vec()])
    }

    /// 98.920: the same for an output or error redirection.
    pub(crate) fn stream_not_writeable(file: &[u8], answered: &[u8]) -> Raised {
        Raised::syntax(98, 920, vec![file.to_vec(), answered.to_vec()])
    }

    /// 98.997: `REPLACE` or `APPEND` given with a `USING` target that is a
    /// stream object rather than a name, where neither option means anything.
    pub(crate) fn stream_target_option() -> Raised {
        Raised::syntax(98, 997, Vec::new())
    }

    /// 98.922: the same for a `RexxQueue` target.
    pub(crate) fn queue_target_option() -> Raised {
        Raised::syntax(98, 922, Vec::new())
    }

    /// 98.923: a pipe this crate could not create or drive. The substitution
    /// is the system's own description of the failure.
    pub(crate) fn redirection_failed(error: &str) -> Raised {
        Raised::syntax(98, 923, vec![error.as_bytes().to_vec()])
    }

    /// 98.998: an `ADDRESS ... WITH INPUT STEM` whose stem carries no size
    /// count of its own in element 0.
    pub(crate) fn stem_without_a_size(stem: &[u8]) -> Raised {
        Raised::syntax(98, 998, vec![stem.to_vec()])
    }

    /// 26.904: the same element 0, present and not a whole number.
    pub(crate) fn stem_size_not_whole(stem: &[u8], found: &[u8]) -> Raised {
        Raised::syntax(26, 904, vec![stem.to_vec(), found.to_vec()])
    }

    /// 98.924: an `ADDRESS ... WITH INPUT USING` object that is neither a
    /// string, a stem, a stream nor anything answering an array.
    pub(crate) fn address_input_source(object: &[u8]) -> Raised {
        Raised::syntax(98, 924, vec![object.to_vec()])
    }

    /// 98.996: the same for an `OUTPUT` or `ERROR` target, which the one
    /// message covers both of.
    pub(crate) fn address_output_target(object: &[u8]) -> Raised {
        Raised::syntax(98, 996, vec![object.to_vec()])
    }

    pub(crate) fn invalid_stream_name(found: &[u8]) -> Raised {
        Raised::syntax(40, 27, vec![b"STREAM".to_vec(), found.to_vec()])
    }

    /// 40.19: `DATE`/`TIME`'s input-conversion argument does not parse under
    /// the input style it was given, or parses but is out of range for it
    /// (`Error_Incorrect_call_format_invalid`, both builtins' own
    /// input-conversion blocks). `found` is the argument's own rendered text
    /// and `style` the single upcased input-style byte, never the whole
    /// option string -- both measured, rc 216: `date(,'','f')` gives 40.19,
    /// naming argument 2, its value and the format of argument 3, `F`,
    /// and `date('D','367', 'D')` (2026 is not a leap year) gives the same
    /// shape naming `"D"`.
    pub(crate) fn date_format_invalid(routine: &[u8], found: &[u8], style: u8) -> Raised {
        Raised::syntax(40, 19, vec![routine.to_vec(), found.to_vec(), vec![style]])
    }

    /// 40.29: `TIME`'s elapsed-time output styles (`E`/`R`) refuse an input
    /// conversion argument outright, before the input is even parsed.
    pub(crate) fn invalid_conversion(routine: &[u8], style: u8) -> Raised {
        Raised::syntax(40, 29, vec![routine.to_vec(), vec![style]])
    }

    /// 40.43: a `DATE`/`TIME` separator argument is not exactly one
    /// non-alphanumeric byte and not the null string either.
    pub(crate) fn separator_not_a_char(routine: &[u8], position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            43,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.44: a `DATE`/`TIME` argument's own format is incompatible with a
    /// separator supplied elsewhere in the call. Three call sites share this
    /// one shape, each measured:
    /// ```text
    /// date('b',,,'')                    names DATE, argument 1, `B` and argument 4.
    /// date(,'20070922','w',,'-')        names DATE, argument 3, `W` and argument 5.
    /// date(,'1 May 2022',,,'-')         names DATE, argument 2, `1 May 2022` and
    ///                                    argument 5.
    /// ```
    pub(crate) fn format_incompatible_separator(
        routine: &[u8],
        position: usize,
        value: &[u8],
        other_position: usize,
    ) -> Raised {
        Raised::syntax(
            40,
            44,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                value.to_vec(),
                other_position.to_string().into_bytes(),
            ],
        )
    }

    /// 93.923: a length argument converted to a whole number but is
    /// negative. No routine name and no position in the message, only the
    /// value.
    pub(crate) fn invalid_length(found: &[u8]) -> Raised {
        Raised::syntax(93, 923, vec![found.to_vec()])
    }

    /// 93.924: a position argument converted to a whole number but is zero
    /// or negative. Same shape and same rc 163 as [`invalid_length`](Self::invalid_length), and
    /// `found` is likewise the converted value -- measured,
    /// `substr('abc','0.0')` reports `found "0"`.
    pub(crate) fn invalid_position(found: &[u8]) -> Raised {
        Raised::syntax(93, 924, vec![found.to_vec()])
    }

    /// 93.922: a method's pad argument is a string that is not exactly one
    /// byte. `found` is the argument's own rendered bytes, at the same rc 163
    /// as [`invalid_length`] and [`invalid_position`] -- measured,
    /// `.MutableBuffer~new('abcabc')~substr(1, 2, 'xx')` reports 93.922
    /// with the value `xx`, and `''` and `12` report the values `""` and
    /// `12`.
    ///
    /// [`invalid_length`]: Self::invalid_length
    /// [`invalid_position`]: Self::invalid_position
    pub(crate) fn incorrect_pad(found: &[u8]) -> Raised {
        Raised::syntax(93, 922, vec![found.to_vec()])
    }

    /// 93.906: a count argument converted to a whole number but is negative.
    /// `position` is 1-based **in the underlying method's argument list**,
    /// which is the builtin's own list less the positions the method takes
    /// as its receiver and its earlier operands -- measured,
    /// `copies('ab',-1)` names argument 1, `insert('-','abc',-1)`
    /// names argument 2 and `changestr('a','banana','X',-1)`
    /// names argument 3, from builtin positions 2, 3 and 4.
    pub(crate) fn argument_not_non_negative(position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            93,
            906,
            vec![position.to_string().into_bytes(), found.to_vec()],
        )
    }

    /// 5: a result string too large to allocate. No sub-number and no
    /// substitution, which is why this is the one raiser here built with a
    /// sub of `0`: measured, `say left('ab','999999999999999999')` prints
    /// ```text
    ///      1 *-* say left('ab','999999999999999999')
    /// Error 5 running /abs/p.rex line 1:  <text of 5>
    /// ```
    pub(crate) fn system_resources() -> Raised {
        Raised::syntax(5, 0, Vec::new())
    }

    /// 40.28: an argument that has to be either a character class name or a
    /// single character is neither. Substitutions as [`argument_not_whole`]'s.
    ///
    /// [`argument_not_whole`]: Self::argument_not_whole
    pub(crate) fn argument_not_a_pad_or_class_name(
        routine: &[u8],
        position: usize,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            28,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 93.927: `D2X`/`D2C` were asked to convert a negative value without a
    /// length to hold the sign extension. No substitutions.
    pub(crate) fn length_required_for_negative() -> Raised {
        Raised::syntax(93, 927, Vec::new())
    }

    /// 93.928: `D2X`'s value argument is not a whole number the current
    /// `NUMERIC DIGITS` can hold. `found` is the argument's own **rendered
    /// value**, which is the pair with [`argument_not_whole`]'s measurement:
    /// `numeric digits 3 ; zz = 2 / 3 ; numeric digits 9 ; say d2x(zz)`
    /// reports `found "0.667"`.
    ///
    /// [`argument_not_whole`]: Self::argument_not_whole
    pub(crate) fn d2x_value_not_whole(found: &[u8]) -> Raised {
        Raised::syntax(93, 928, vec![found.to_vec()])
    }

    /// 93.929: [`d2x_value_not_whole`]'s twin for `D2C`, measured to be the
    /// same rule with a different number -- `d2c('abc')` and `d2x('abc')`
    /// differ only in the sub-code and the routine the text names.
    ///
    /// [`d2x_value_not_whole`]: Self::d2x_value_not_whole
    pub(crate) fn d2c_value_not_whole(found: &[u8]) -> Raised {
        Raised::syntax(93, 929, vec![found.to_vec()])
    }

    /// 93.935: `X2D`'s *result* does not fit the current `NUMERIC DIGITS`.
    /// The substitution is the setting itself, not the value.
    pub(crate) fn x2d_result_too_large(digits: u64) -> Raised {
        Raised::syntax(93, 935, vec![digits.to_string().into_bytes()])
    }

    /// 93.936: [`x2d_result_too_large`](Self::x2d_result_too_large)'s twin for `C2D`.
    pub(crate) fn c2d_result_too_large(digits: u64) -> Raised {
        Raised::syntax(93, 936, vec![digits.to_string().into_bytes()])
    }

    /// 93.931/93.932: a hexadecimal or binary string carries whitespace where
    /// it may not -- at the very start, or at the very end. `position` is
    /// 1-based.
    pub(crate) fn misplaced_whitespace(notation: Notation, position: usize) -> Raised {
        let sub = match notation {
            Notation::Hex => 931,
            Notation::Binary => 932,
        };
        Raised::syntax(93, sub, vec![position.to_string().into_bytes()])
    }

    /// 93.933/93.934: a byte that is neither a digit of the notation nor one
    /// of the two bytes that may separate its groups. The substitution is the
    /// offending byte itself.
    pub(crate) fn invalid_digit(notation: Notation, character: u8) -> Raised {
        let sub = match notation {
            Notation::Hex => 933,
            Notation::Binary => 934,
        };
        Raised::syntax(93, sub, vec![vec![character]])
    }

    /// 93.976/93.977: the groups of a hexadecimal or binary string are not
    /// sized as the notation requires. No substitutions.
    pub(crate) fn invalid_grouping(notation: Notation) -> Raised {
        let sub = match notation {
            Notation::Hex => 976,
            Notation::Binary => 977,
        };
        Raised::syntax(93, sub, Vec::new())
    }

    /// 40.13: `RANDOM`'s seed is negative. `routine` is the builtin's own
    /// name, `position` is 1-based in the call's argument list, and `found`
    /// is the argument's rendered value.
    pub(crate) fn argument_not_non_negative_call(
        routine: &[u8],
        position: usize,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            13,
            vec![
                routine.to_vec(),
                position.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 40.32: `RANDOM`'s range is wider than the generator's own limit of
    /// 999,999,999. The two substitutions are the *arguments as written*,
    /// and an omitted one is the null string.
    pub(crate) fn random_range_too_wide(minimum: &[u8], maximum: &[u8]) -> Raised {
        Raised::syntax(40, 32, vec![minimum.to_vec(), maximum.to_vec()])
    }

    /// 40.33: `RANDOM`'s minimum is above its maximum. Substitutions as
    /// [`random_range_too_wide`]'s, including the null string for an omitted
    /// argument -- measured, `random(-1)` reports `argument 1 ("-1")` and
    /// `argument 2 ("")`.
    ///
    /// [`random_range_too_wide`]: Self::random_range_too_wide
    pub(crate) fn random_bounds_reversed(minimum: &[u8], maximum: &[u8]) -> Raised {
        Raised::syntax(40, 33, vec![minimum.to_vec(), maximum.to_vec()])
    }

    /// 93.903: a `MAX`/`MIN` argument was omitted in place on the path where
    /// the target is an integer object. **`position` is 0-based**, which is
    /// measured rather than mistranscribed: `max(1,,3)` reports `argument 0`,
    /// `max(1,2,,4)` reports `argument 1` and `max(1,2,3,,5)` reports
    /// `argument 2`.
    pub(crate) fn missing_method_argument(position: usize) -> Raised {
        Raised::syntax(93, 903, vec![position.to_string().into_bytes()])
    }

    /// 93.903 for a caller that names its missing argument rather than
    /// numbering it. **Same subcode as [`Raised::missing_method_argument`]
    /// and not a duplicate of it**: the catalogue's one substitution is
    /// whatever the raiser passes, and `SEEK` passes a word where `MAX`/`MIN`
    /// pass a position -- measured, `s~seek('write')` is `argument SEEK is
    /// required`.
    pub(crate) fn missing_argument_named(argument: &str) -> Raised {
        Raised::syntax(93, 903, vec![argument.as_bytes().to_vec()])
    }

    /// 93.958: a transient stream cannot be positioned. Raised **after** the
    /// options are parsed, so a transient stream with a bad option answers the
    /// bare 93 instead -- measured on `/dev/null` opened for writing.
    pub(crate) fn transient_positioning() -> Raised {
        Raised::syntax(93, 958, Vec::new())
    }

    /// 93.952: a method source array holds something that is not a string.
    pub(crate) fn method_source_not_all_strings(position: &str) -> Raised {
        Raised::syntax(93, 952, vec![position.as_bytes().to_vec()])
    }

    /// 93.961: a source that is neither a string nor an array, where only
    /// those two are taken -- `Method~new`, `Routine~new`, `Package~new`.
    pub(crate) fn source_not_string_or_array(position: &str) -> Raised {
        Raised::syntax(93, 961, vec![position.as_bytes().to_vec()])
    }

    /// 93.974: a method that is neither a string, an array nor a `Method`
    /// object -- `newMethodObject`'s refusal.
    pub(crate) fn not_a_method_or_source(position: &str) -> Raised {
        Raised::syntax(93, 974, vec![position.as_bytes().to_vec()])
    }

    /// 93.902: a message send passed more arguments than the method takes.
    /// `arity` is the count the method **declares**, not the count that
    /// arrived -- measured, `'abc'~length(1)` reports `0 expected` and
    /// `'abc'~hasMethod('a','b')` reports `1 expected`, both at rc 163.
    pub(crate) fn too_many_method_arguments(arity: usize) -> Raised {
        Raised::syntax(93, 902, vec![arity.to_string().into_bytes()])
    }

    /// 93.953: an argument of a method that has to be one of a set of classes
    /// is none of them. `wanted` is the description the raise site supplies.
    pub(crate) fn argument_not_convertible(position: usize, wanted: &str) -> Raised {
        Raised::syntax(
            93,
            953,
            vec![
                position.to_string().into_bytes(),
                wanted.as_bytes().to_vec(),
            ],
        )
    }

    /// 93.979: a condition name that the raise or throw it was given to does
    /// not accept. `found` is the name as given.
    pub(crate) fn invalid_condition_name(found: &[u8]) -> Raised {
        Raised::syntax(93, 979, vec![found.to_vec()])
    }

    /// 93.980: a condition that carries a return code thrown without one.
    pub(crate) fn condition_rc_missing(condition: &[u8]) -> Raised {
        Raised::syntax(93, 980, vec![condition.to_vec()])
    }

    /// 93.981: a condition that carries no return code thrown with one.
    pub(crate) fn condition_rc_extra(condition: &[u8]) -> Raised {
        Raised::syntax(93, 981, vec![condition.to_vec()])
    }

    /// 93.982: a condition description that is not a string. `found` is the
    /// object's string value.
    pub(crate) fn condition_description_not_string(found: &[u8]) -> Raised {
        Raised::syntax(93, 982, vec![found.to_vec()])
    }

    /// 93.983: an entry of a condition object that does not hold what the
    /// condition needs. `entry` names the entry and `wanted` what it must be.
    fn condition_object_entry(entry: &str, wanted: &str) -> Raised {
        Raised::syntax(
            93,
            983,
            vec![entry.as_bytes().to_vec(), wanted.as_bytes().to_vec()],
        )
    }

    /// 93.983 for a condition object whose `CONDITION` is not a string.
    pub(crate) fn condition_object_no_name() -> Raised {
        Raised::condition_object_entry("CONDITION", "a string")
    }

    /// 93.983 for a `SYNTAX` condition object whose `CODE` is not a string
    /// naming a valid error number.
    pub(crate) fn syntax_condition_code() -> Raised {
        Raised::condition_object_entry("CODE", "a valid error number for a SYNTAX condition")
    }

    /// 93.983 for a `SYNTAX` condition object whose `ADDITIONAL` is not an
    /// `Array`.
    pub(crate) fn syntax_condition_additional() -> Raised {
        Raised::condition_object_entry("ADDITIONAL", "an array for a SYNTAX condition")
    }

    /// 93.984: `RaiseCondition` asked for a `SYNTAX` condition, which needs an
    /// error number it has no way to give.
    pub(crate) fn raise_condition_syntax() -> Raised {
        Raised::syntax(93, 984, Vec::new())
    }

    /// 93.985: a name given for a variable that is not a variable's name.
    pub(crate) fn invalid_variable_name(found: &[u8]) -> Raised {
        Raised::syntax(93, 985, vec![found.to_vec()])
    }

    /// 98.954: a `CommandContext` used after its command ended, or from an
    /// activity other than its command's. `when` says which.
    pub(crate) fn command_context_unusable(when: &str) -> Raised {
        Raised::syntax(98, 954, vec![when.as_bytes().to_vec()])
    }

    /// 98.907: a native method run on a receiver of a kind it cannot work
    /// on, reached by borrowing the method onto an object of another class.
    /// `class` names the class, or classes, the receiver has to be one of.
    pub(crate) fn receiver_kind(class: &(impl AsRef<[u8]> + ?Sized)) -> Raised {
        Raised::syntax(98, 907, vec![class.as_ref().to_vec()])
    }

    /// 98.994: the object `SUPPLIER` answered for a methods argument is not a
    /// `Supplier`. One substitution, the default name of the object the
    /// methods were taken from.
    pub(crate) fn no_supplier(found: &[u8]) -> Raised {
        Raised::syntax(98, 994, vec![found.to_vec()])
    }

    /// 93.905: an argument of a method that has to be a whole number is not one.
    pub(crate) fn method_argument_not_whole(position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            93,
            905,
            vec![position.to_string().into_bytes(), found.to_vec()],
        )
    }

    /// 93.965: a message resolved to an `ABSTRACT` method.
    pub(crate) fn abstract_method(name: &[u8]) -> Raised {
        Raised::syntax(93, 965, vec![name.to_vec()])
    }

    /// 93.901: a method was given fewer arguments than it needs. `expected` is
    /// the count the message names.
    pub(crate) fn not_enough_method_arguments(expected: usize) -> Raised {
        Raised::syntax(93, 901, vec![expected.to_string().into_bytes()])
    }

    /// 93.966: a `Queue` insertion or replacement index is past its last
    /// item.
    pub(crate) fn incorrect_queue_index(position: usize) -> Raised {
        Raised::syntax(93, 966, vec![position.to_string().into_bytes()])
    }

    /// 93.967: a class whose instances come only from native code was sent
    /// `NEW`.
    pub(crate) fn unsupported_new_method(id: &[u8]) -> Raised {
        Raised::syntax(93, 967, vec![id.to_vec()])
    }

    /// 93.918: a `Queue` index names a position it does not hold.
    pub(crate) fn incorrect_list_index(index: &[u8]) -> Raised {
        Raised::syntax(93, 918, vec![index.to_vec()])
    }

    /// 98.975: a sort or an index list met an array with a hole in it.
    pub(crate) fn missing_array_element(position: usize) -> Raised {
        Raised::syntax(98, 975, vec![position.to_string().into_bytes()])
    }

    /// 93.939: an `Array` given as an index list has more than one dimension.
    /// Under a trap, `(1,2)~at(.array~new(2,2))` gives 93.939, naming
    /// argument 1.
    pub(crate) fn index_list_not_single_dimensional(position: usize) -> Raised {
        Raised::syntax(93, 939, vec![position.to_string().into_bytes()])
    }

    /// 93.954: a method that only works on a single-dimensional array was
    /// sent to one with more.
    pub(crate) fn single_dimension_only(method: &str) -> Raised {
        Raised::syntax(93, 954, vec![method.as_bytes().to_vec()])
    }

    /// 93.949: a `Set` or a `Bag` was given an index that is not its value.
    pub(crate) fn index_does_not_match() -> Raised {
        Raised::syntax(93, 949, Vec::new())
    }

    /// 26.903: a `COMPARE` method answered something that is not a whole
    /// number.
    pub(crate) fn compare_result_not_whole(found: &[u8]) -> Raised {
        Raised::syntax(26, 903, vec![found.to_vec()])
    }

    /// 26.902: a `COMPARETO` method answered something that is not a whole
    /// number.
    pub(crate) fn compare_to_result_not_whole(found: &[u8]) -> Raised {
        Raised::syntax(26, 902, vec![found.to_vec()])
    }

    /// 93.937: a `Supplier` was asked for a pair it no longer has.
    pub(crate) fn no_more_supplier_items() -> Raised {
        Raised::syntax(93, 937, Vec::new())
    }

    /// 93.926: an array subscript list is longer than the array's dimension.
    pub(crate) fn too_many_subscripts(expected: usize) -> Raised {
        Raised::syntax(93, 926, vec![expected.to_string().into_bytes()])
    }

    /// 93.925: an array subscript list is shorter than the array's dimension.
    pub(crate) fn not_enough_subscripts(expected: usize) -> Raised {
        Raised::syntax(93, 925, vec![expected.to_string().into_bytes()])
    }

    /// 93.959: an array size or dimension product past the fixed-array size
    /// limit. `max` is that bound, which the message names.
    pub(crate) fn array_too_big(max: u64) -> Raised {
        Raised::syntax(93, 959, vec![max.to_string().into_bytes()])
    }

    /// 93.907: an argument of a method fails the positive-whole-number check.
    /// `position` is 1-based and `found` the argument's own rendered bytes.
    pub(crate) fn method_argument_not_positive(position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            93,
            907,
            vec![position.to_string().into_bytes(), found.to_vec()],
        )
    }

    /// 88.914: a `target~name:scope` override whose scope expression did not
    /// evaluate to a class object.
    pub(crate) fn scope_override_not_a_class() -> Raised {
        Raised::syntax(88, 914, vec![b"SCOPE".to_vec(), b"Class".to_vec()])
    }

    /// 93.957: a `target~name:scope` override whose scope is a class object
    /// the receiver's own behaviour was never given.
    pub(crate) fn scope_override_not_a_scope(target: &[u8], scope: &[u8]) -> Raised {
        Raised::syntax(93, 957, vec![target.to_vec(), scope.to_vec()])
    }

    /// 88.914: an argument the method requires to be a class object is not
    /// one. `argument` is the name the raise site substitutes.
    pub(crate) fn argument_not_a_class(argument: &str) -> Raised {
        Raised::syntax(
            88,
            914,
            vec![argument.as_bytes().to_vec(), b"Class".to_vec()],
        )
    }

    /// 88.914 for a class other than `.Class`: `classArgument(routine,
    /// TheRoutineClass, "routine")` and its neighbours, which substitute the
    /// argument's name and the required class's id.
    pub(crate) fn argument_not_an_instance(argument: &str, class: &str) -> Raised {
        Raised::syntax(
            88,
            914,
            vec![argument.as_bytes().to_vec(), class.as_bytes().to_vec()],
        )
    }

    /// 93.914: a method argument that has to name one of a list --
    /// `Error_Incorrect_method_list`. It substitutes the argument's position,
    /// the list as the raise site spells it (its own quoting included), and
    /// the value found.
    pub(crate) fn method_argument_not_in_list(position: usize, list: &str, found: &[u8]) -> Raised {
        Raised::syntax(
            93,
            914,
            vec![
                position.to_string().into_bytes(),
                list.as_bytes().to_vec(),
                found.to_vec(),
            ],
        )
    }

    /// 88.901: a method argument that is named rather than numbered was
    /// omitted.
    pub(crate) fn missing_named_argument(argument: &str) -> Raised {
        Raised::syntax(88, 901, vec![argument.as_bytes().to_vec()])
    }

    /// 88.907: a native routine's argument is outside the range that routine
    /// declares. `argument` is the name the message uses -- these routines
    /// name their arguments rather than numbering them -- and the bounds are
    /// the routine's own, not a property of the type. Distinct from
    /// [`Raised::argument_out_of_range`], which is 40.903 and whose bounds are
    /// fixed in the message text.
    /// 88.902: a native routine's argument is not a number. `argument` is
    /// the name the message uses, as these routines name rather than number
    /// theirs.
    pub(crate) fn native_argument_not_a_number(argument: &str, found: &[u8]) -> Raised {
        Raised::syntax(88, 902, vec![argument.as_bytes().to_vec(), found.to_vec()])
    }

    pub(crate) fn native_argument_out_of_range(
        argument: &str,
        minimum: i64,
        maximum: i64,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            88,
            907,
            vec![
                argument.as_bytes().to_vec(),
                minimum.to_string().into_bytes(),
                maximum.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// [`Raised::native_argument_out_of_range`] for a bound no `i64` holds: a
    /// `size_t` parameter's maximum is 18446744073709551615, which the message
    /// prints verbatim.
    pub(crate) fn native_argument_out_of_range_unsigned(
        argument: &str,
        minimum: u64,
        maximum: u64,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            88,
            907,
            vec![
                argument.as_bytes().to_vec(),
                minimum.to_string().into_bytes(),
                maximum.to_string().into_bytes(),
                found.to_vec(),
            ],
        )
    }

    /// 88.908: a method argument is the null string. `position` is 1-based in
    /// the method's own argument list.
    pub(crate) fn argument_null(position: usize) -> Raised {
        Raised::syntax(88, 908, vec![position.to_string().into_bytes()])
    }

    /// 88.939: a method argument that has to be an `::OPTIONS` directive is
    /// not one; `found` is the argument.
    pub(crate) fn argument_not_options_directive(position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            88,
            939,
            vec![position.to_string().into_bytes(), found.to_vec()],
        )
    }

    /// 88.940: a method argument holds a character it must not. `what` names
    /// the characters it must not hold, and `found` the one it held.
    pub(crate) fn argument_must_not_contain(position: usize, what: &str, found: &str) -> Raised {
        Raised::syntax(
            88,
            940,
            vec![
                position.to_string().into_bytes(),
                what.as_bytes().to_vec(),
                found.as_bytes().to_vec(),
            ],
        )
    }

    /// 88.909: a method argument has no string value. `position` is
    /// 1-based in the method's own argument list.
    pub(crate) fn argument_needs_a_string_value(position: usize) -> Raised {
        Raised::syntax(88, 909, vec![position.to_string().into_bytes()])
    }

    /// [`Raised::argument_needs_a_string_value`] for a native method's declared
    /// string parameter. For example, `Error 88 running <declaring package>:`
    /// with no line.
    pub(crate) fn native_argument_needs_a_string_value(position: usize) -> Raised {
        let mut raised = Raised::argument_needs_a_string_value(position);
        raised.delivery.lineless = true;
        raised
    }

    /// 88.921: a native argument declared `double` has no value as one. `found`
    /// is the argument's own rendered bytes. For example, `RxCalcSqrt('abc')`
    /// names argument 1 and the value `abc`.
    pub(crate) fn native_argument_not_a_double(position: usize, found: &[u8]) -> Raised {
        let mut raised = Raised::syntax(
            88,
            921,
            vec![position.to_string().into_bytes(), found.to_vec()],
        );
        raised.delivery.lineless = true;
        raised
    }

    /// 88.905: a native argument declared `positive_wholenumber_t` is not a
    /// whole number from one up. For example, `RxCalcSqrt(2, 0)` names argument 2
    /// and the value `0`.
    pub(crate) fn native_argument_not_positive(position: usize, found: &[u8]) -> Raised {
        let mut raised = Raised::syntax(
            88,
            905,
            vec![position.to_string().into_bytes(), found.to_vec()],
        );
        raised.delivery.lineless = true;
        raised
    }

    /// 88.904: a native argument declared `nonnegative_wholenumber_t` is not a
    /// whole number from zero up. For example, through `orxmethod`'s
    /// `TestNonnegativeWholeNumberArg(-1)` the error names argument 1 and the
    /// value `-1`.
    pub(crate) fn native_argument_not_nonnegative(position: usize, found: &[u8]) -> Raised {
        let mut raised = Raised::syntax(
            88,
            904,
            vec![position.to_string().into_bytes(), found.to_vec()],
        );
        raised.delivery.lineless = true;
        raised
    }

    /// 88.907: a native argument declared as a C integer is not a whole number
    /// in that type's range. For example, through `orxmethod`'s
    /// `TestIntArg('x')` the error names argument 1, the range of the type and
    /// the value `x`.
    pub(crate) fn native_argument_outside_range(
        position: usize,
        min: i128,
        max: i128,
        found: &[u8],
    ) -> Raised {
        let mut raised = Raised::syntax(
            88,
            907,
            vec![
                position.to_string().into_bytes(),
                min.to_string().into_bytes(),
                max.to_string().into_bytes(),
                found.to_vec(),
            ],
        );
        raised.delivery.lineless = true;
        raised
    }

    /// 34.901: a native argument declared `logical_t` is not exactly `0` or
    /// `1`. For example, through `orxmethod`'s `TestLogicalArg(3)` the insert
    /// is the value `3`.
    pub(crate) fn native_argument_not_logical(found: &[u8]) -> Raised {
        let mut raised = Raised::syntax(34, 901, vec![found.to_vec()]);
        raised.delivery.lineless = true;
        raised
    }

    /// 98.913: a native argument declared `RexxArrayObject` has no
    /// single-dimensional array value. For example, through `orxmethod`'s
    /// `TestArrayArg(.object~new)` the error names the object, `an Object`.
    pub(crate) fn native_argument_not_an_array(found: &[u8]) -> Raised {
        let mut raised = Raised::syntax(98, 913, vec![found.to_vec()]);
        raised.delivery.lineless = true;
        raised
    }

    /// 88.914: a native argument is not an instance of the class its declared
    /// type requires. For example, through `orxmethod`'s `TestClassArg(1)`
    /// the error names argument 1 and the class `Class`.
    pub(crate) fn native_argument_not_an_instance(position: usize, class: &str) -> Raised {
        let mut raised = Raised::syntax(
            88,
            914,
            vec![position.to_string().into_bytes(), class.as_bytes().to_vec()],
        );
        raised.delivery.lineless = true;
        raised
    }

    /// 88.919: a native argument declared `POINTERSTRING` is not an address
    /// written after `0x`. For example, through `orxmethod`'s
    /// `TestPointerStringArg('zz')` the error names argument 1 and the value
    /// `zz`.
    pub(crate) fn native_argument_not_a_pointer(position: usize, found: &[u8]) -> Raised {
        let mut raised = Raised::syntax(
            88,
            919,
            vec![position.to_string().into_bytes(), found.to_vec()],
        );
        raised.delivery.lineless = true;
        raised
    }

    /// A native argument declared `RexxStemObject` is not a stem, nor in a
    /// routine a stem's name: 93.969 in a method and 40.919 in a routine. For
    /// example, through `orxmethod`'s `TestStemArg('zz')`, rc 163, the error
    /// names argument 1 and the value `zz`; through `orxfunction`'s
    /// `TestStemArg('a.b')` it names argument 1 and the value `a.b`.
    pub(crate) fn native_argument_not_a_stem(
        method: bool,
        position: usize,
        found: &[u8],
    ) -> Raised {
        let inserts = vec![position.to_string().into_bytes(), found.to_vec()];
        let mut raised = if method {
            Raised::syntax(93, 969, inserts)
        } else {
            Raised::syntax(40, 919, inserts)
        };
        raised.delivery.lineless = true;
        raised
    }

    /// 40.1: a routine of an internal package failed (`InvalidRoutine`).
    /// `routine` is the upcased name.
    pub(crate) fn routine_failed(routine: &[u8]) -> Raised {
        Raised::syntax(40, 1, vec![routine.to_vec()])
    }

    /// 40.919 raised by a routine's own body rather than its argument
    /// marshalling, so it names the calling clause's line.
    pub(crate) fn stem_argument_unresolved(position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            40,
            919,
            vec![position.to_string().into_bytes(), found.to_vec()],
        )
    }

    /// 40.920: `routine`'s `argument` is not one of `options`.
    pub(crate) fn invalid_routine_option(
        routine: &str,
        argument: &str,
        options: &str,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            920,
            vec![
                routine.as_bytes().to_vec(),
                argument.as_bytes().to_vec(),
                options.as_bytes().to_vec(),
                found.to_vec(),
            ],
        )
    }

    /// 40.23 as a routine of this package raises it, naming the argument
    /// rather than numbering it: `argument` of `routine` is not exactly one
    /// character.
    pub(crate) fn routine_argument_not_a_character(
        routine: &str,
        argument: &str,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            23,
            vec![
                routine.as_bytes().to_vec(),
                argument.as_bytes().to_vec(),
                found.to_vec(),
            ],
        )
    }

    /// 40.21: `Error_Incorrect_call_null`, the argument at `position` of the
    /// routine named `routine` is the null string.
    pub(crate) fn routine_null_argument(routine: &str, position: usize) -> Raised {
        Raised::syntax(
            40,
            21,
            vec![
                routine.as_bytes().to_vec(),
                position.to_string().into_bytes(),
            ],
        )
    }

    /// 40.928: the `argument` of the routine named `routine` holds a letter
    /// that is none of `letters`; `found` is the argument.
    pub(crate) fn routine_option_combination(
        routine: &str,
        argument: &str,
        letters: &str,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            928,
            vec![
                routine.as_bytes().to_vec(),
                argument.as_bytes().to_vec(),
                letters.as_bytes().to_vec(),
                found.to_vec(),
            ],
        )
    }

    /// 40.929: the mask at `position` of the routine named `routine` is longer
    /// than `longest` characters or holds a character that is none of
    /// `characters`; `found` is the mask.
    pub(crate) fn routine_mask(
        routine: &str,
        position: usize,
        longest: usize,
        characters: &str,
        found: &[u8],
    ) -> Raised {
        Raised::syntax(
            40,
            929,
            vec![
                routine.as_bytes().to_vec(),
                position.to_string().into_bytes(),
                longest.to_string().into_bytes(),
                characters.as_bytes().to_vec(),
                found.to_vec(),
            ],
        )
    }

    /// 40.925: the argument at `position` is not an array, a stem or a stem
    /// name. The substitution is the stem that failed to resolve, which is
    /// null, so the value it reports is always empty.
    pub(crate) fn not_an_array_or_stem(position: usize) -> Raised {
        Raised::syntax(40, 925, vec![position.to_string().into_bytes(), Vec::new()])
    }

    /// 40.921: `last`, named `last_name`, is below `first`.
    pub(crate) fn arguments_out_of_order(
        last_name: &str,
        last: i64,
        first_name: &str,
        first: i64,
    ) -> Raised {
        Raised::syntax(
            40,
            921,
            vec![
                last_name.as_bytes().to_vec(),
                last.to_string().into_bytes(),
                first_name.as_bytes().to_vec(),
                first.to_string().into_bytes(),
            ],
        )
    }

    /// 40.922: a stem argument's element 0 is not a usable count.
    pub(crate) fn stem_count_invalid() -> Raised {
        Raised::syntax(40, 922, Vec::new())
    }

    /// 40.923: an operation past the stem array's `size`.
    pub(crate) fn stem_range(size: i64) -> Raised {
        Raised::syntax(40, 923, vec![size.to_string().into_bytes()])
    }

    /// 40.924: the stem array has no element at `position`.
    pub(crate) fn stem_element_unset(position: i64) -> Raised {
        Raised::syntax(40, 924, vec![position.to_string().into_bytes()])
    }

    /// 88.909 for an argument that is named rather than numbered.
    pub(crate) fn named_argument_needs_a_string_value(argument: &str) -> Raised {
        Raised::syntax(88, 909, vec![argument.as_bytes().to_vec()])
    }

    /// 88.910: a pad argument that is named rather than numbered is a string
    /// that is not exactly one byte. `found` is the argument's own rendered
    /// bytes.
    pub(crate) fn named_argument_invalid_pad(argument: &str, found: &[u8]) -> Raised {
        Raised::syntax(88, 910, vec![argument.as_bytes().to_vec(), found.to_vec()])
    }

    /// 88.911: a length argument that is named rather than numbered did not
    /// convert to a non-negative whole number. `found` is the argument's own
    /// rendered bytes.
    pub(crate) fn named_argument_invalid_length(argument: &str, found: &[u8]) -> Raised {
        Raised::syntax(88, 911, vec![argument.as_bytes().to_vec(), found.to_vec()])
    }

    /// 88.912: a position argument that is named rather than numbered did not
    /// convert to a positive whole number. `found` is the argument's own
    /// rendered bytes.
    pub(crate) fn named_argument_invalid_position(argument: &str, found: &[u8]) -> Raised {
        Raised::syntax(88, 912, vec![argument.as_bytes().to_vec(), found.to_vec()])
    }

    /// 93.915: a method's option argument is not one of the letters it accepts.
    /// `options` is the accepted set as the message spells it and `found` is
    /// the argument's own rendered bytes.
    pub(crate) fn method_option_not_recognised(options: &str, found: &[u8]) -> Raised {
        Raised::syntax(93, 915, vec![options.as_bytes().to_vec(), found.to_vec()])
    }

    /// 93.970: `Class~copy`, which is answered for no class object. `object` is
    /// the receiver's own string value.
    pub(crate) fn copy_not_supported(object: &[u8]) -> Raised {
        Raised::syntax(93, 970, vec![object.to_vec()])
    }

    /// 93.972: a `~send`/`~start` message name that is neither a string nor
    /// an array. `found` is the value's own string value.
    pub(crate) fn message_name_shape(found: &[u8]) -> Raised {
        Raised::syntax(93, 972, vec![found.to_vec()])
    }

    /// 93.946: a `~send`/`~start` message name that is an array of any shape
    /// but a single dimension of two elements. No substitution.
    pub(crate) fn message_array_shape() -> Raised {
        Raised::syntax(93, 946, vec![])
    }

    /// 97.1: the receiver's behaviour answers no method of that name.
    /// `target` is the receiver's own **string value** and `name` the
    /// message as the send spells it, already upcased by the parser.
    pub(crate) fn no_method(target: &[u8], name: &[u8]) -> Raised {
        Raised::syntax(97, 1, vec![target.to_vec(), name.to_vec()])
    }

    /// 97.2: the method is `PRIVATE` and the caller was refused. The
    /// substitutions are [`Raised::no_method`]'s.
    pub(crate) fn private_method(target: &[u8], name: &[u8]) -> Raised {
        Raised::syntax(97, 2, vec![target.to_vec(), name.to_vec()])
    }

    /// 97.3: the method is `PACKAGE` and the caller is in another package.
    /// The substitutions are [`Raised::no_method`]'s.
    pub(crate) fn package_scope_method(target: &[u8], name: &[u8]) -> Raised {
        Raised::syntax(97, 3, vec![target.to_vec(), name.to_vec()])
    }

    /// 97.4: a `::CONSTANT` accessor whose expression form has not been
    /// evaluated yet. `target` is the receiver's own string value and `name`
    /// the constant, upcased as the directive installed it.
    pub(crate) fn constant_not_initialized(target: &[u8], name: &[u8]) -> Raised {
        Raised::syntax(97, 4, vec![target.to_vec(), name.to_vec()])
    }

    /// The `NOMETHOD` condition a dispatch miss raises, whose untrapped
    /// rendering is [`Raised::no_method`]'s own 97.1.
    /// ```text
    ///                C           D            E    RC
    /// nomethod trap  NOMETHOD    NOSUCHMSG    ''   untouched
    /// syntax   trap  SYNTAX      ''           1    97
    /// ```
    pub(crate) fn nomethod(report: Raised, name: &[u8]) -> Raised {
        Raised {
            condition: Cow::Borrowed("NOMETHOD"),
            rc: None,
            description: Some(name.to_vec()),
            ..report
        }
    }

    /// The `NOSTRING` condition the required-string protocol raises when the
    /// receiver has no string value and something is armed to take it.
    pub(crate) fn nostring(readable: &[u8]) -> Raised {
        Raised {
            description: Some(readable.to_vec()),
            ..Raised::condition(Cow::Borrowed("NOSTRING"))
        }
    }

    /// 98.973, what `::OPTIONS NOSTRING SYNTAX` turns an untrapped NOSTRING
    /// into.
    pub(crate) fn nostring_syntax(readable: &[u8]) -> Raised {
        Raised::syntax(98, 973, vec![readable.to_vec()])
    }

    /// 98.970, what `::OPTIONS ERROR SYNTAX` turns a command's `ERROR` into:
    /// the condition's `DESCRIPTION` and `RC`. The catalogue quotes `&1`
    /// itself, so a command's description is the string as the program wrote
    /// it and nothing more -- measured, for `sh -c 'exit 3'` the error names
    /// that command and the return code 3, at rc 158.
    pub(crate) fn error_syntax(description: &[u8], rc: &[u8]) -> Raised {
        Raised::syntax(98, 970, vec![description.to_vec(), rc.to_vec()])
    }

    /// 98.971, the same for `FAILURE`, whose wording is "failed with" where
    /// [`Raised::error_syntax`]'s is "ended with".
    pub(crate) fn failure_syntax(description: &[u8], rc: &[u8]) -> Raised {
        Raised::syntax(98, 971, vec![description.to_vec(), rc.to_vec()])
    }

    /// 98.921: `ADDRESS ... WITH` to an environment whose handler does not
    /// redirect. The substitution is the environment name as the program gave
    /// it.
    pub(crate) fn redirection_not_supported(environment: &[u8]) -> Raised {
        Raised::syntax(98, 921, vec![environment.to_vec()])
    }

    /// 98.974, what `::OPTIONS NOTREADY SYNTAX` turns an untrapped NOTREADY
    /// into. `name` is the stream's name as the program wrote it, not the
    /// qualified path -- measured, the error names `n.txt` at rc 158.
    /// From a command handler's condition (`command.rs`'s `escalated`), the
    /// condition's description instead.
    pub(crate) fn notready_syntax(name: &[u8]) -> Raised {
        Raised::syntax(98, 974, vec![name.to_vec()])
    }

    /// 98.986, what `::OPTIONS NOVALUE SYNTAX` turns an untrapped NOVALUE
    /// into.
    pub(crate) fn unassigned_variable(name: &[u8]) -> Raised {
        Raised::syntax(98, 986, vec![name.to_vec()])
    }

    /// 91.999: a message used where a value was wanted returned none.
    /// `name` is the message as the send spells it, already upcased.
    pub(crate) fn no_result(name: &[u8]) -> Raised {
        Raised::syntax(91, 999, vec![name.to_vec()])
    }

    /// The traceback line a method activation contributes when its package
    /// carries no source -- the sourceless method line, reached from the
    /// traceback when no source is available.
    pub(crate) fn sourceless_method_line(name: &[u8], scope: &[u8], package: &[u8]) -> Vec<u8> {
        message_text(
            correxxt_inventory::errors::E101_24,
            [name.to_vec(), scope.to_vec(), package.to_vec()],
        )
    }

    /// The same for a routine activation: `formatSourcelessTraceLine`'s
    /// `isRoutine()` arm.
    pub(crate) fn sourceless_routine_line(name: &[u8], package: &[u8]) -> Vec<u8> {
        message_text(
            correxxt_inventory::errors::E101_25,
            [name.to_vec(), package.to_vec()],
        )
    }

    /// The same for an activation that is a whole program rather than a
    /// method -- `formatSourcelessTraceLine`'s `else` arm.
    pub(crate) fn sourceless_program_line(package: &[u8]) -> Vec<u8> {
        message_text(correxxt_inventory::errors::E101_26, [package.to_vec()])
    }

    /// The traceback line a native method activation contributes, rendered
    /// whole. 101.5: the line an interactive-debug pause prints before it
    /// reads, once per activation and unindented.
    pub(crate) fn debug_prompt_line() -> Vec<u8> {
        message_text(correxxt_inventory::errors::E101_5, [])
    }

    /// 101.21: the traceback line a failing routine of an internal package
    /// contributes. The text follows a blank line-number column and the
    /// `*-*` marker, where a clause line has its number and the clause.
    pub(crate) fn compiled_routine_line(name: &[u8]) -> Vec<u8> {
        built_in_frame_line(message_text(
            correxxt_inventory::errors::E101_21,
            [name.to_vec()],
        ))
    }

    /// 101.27, correxxt's own: the traceback line of an internal package
    /// routine called under an external binding
    /// (r[dir.routine.external.traceback]), laid out as
    /// [`Raised::compiled_routine_line`]'s.
    pub(crate) fn external_routine_line(name: &[u8]) -> Vec<u8> {
        built_in_frame_line(message_text(
            correxxt_inventory::errors::E101_27,
            [name.to_vec()],
        ))
    }

    /// 101.20: the traceback line of a built-in method, laid out as
    /// [`Raised::compiled_routine_line`]'s.
    pub(crate) fn compiled_method_line(name: &[u8], scope: &[u8]) -> Vec<u8> {
        built_in_frame_line(message_text(
            correxxt_inventory::errors::E101_20,
            [name.to_vec(), scope.to_vec()],
        ))
    }

    /// 93.904: a `MAX`/`MIN` argument is not a number. `position` is 1-based
    /// **in the underlying method's argument list**, so it is one lower than
    /// the call's own numbering -- measured, `max(1,'a',3)` reports `Method
    /// argument 1` for the call's argument 2, and `max(1,2,'a')` reports
    /// `Method argument 2`.
    pub(crate) fn method_argument_not_a_number(position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            93,
            904,
            vec![position.to_string().into_bytes(), found.to_vec()],
        )
    }

    /// 93.943: the value a numeric builtin was handed as its *target* is not
    /// a number. `method` is the name the message uses, which is the
    /// builtin's own; `found` is the value's rendered bytes.
    pub(crate) fn method_target_not_a_number(method: &[u8], found: &[u8]) -> Raised {
        Raised::syntax(93, 943, vec![method.to_vec(), found.to_vec()])
    }

    /// 93.940: `~MODULO`'s target is a number but not a whole one.
    pub(crate) fn method_target_not_whole(method: &[u8], found: &[u8]) -> Raised {
        Raised::syntax(93, 940, vec![method.to_vec(), found.to_vec()])
    }

    /// 93.962: `~decodeBase64`'s receiver is not a Base64 encoding. No
    /// substitutions -- the message names neither the method nor the value.
    pub(crate) fn invalid_base64() -> Raised {
        Raised::syntax(93, 962, Vec::new())
    }

    /// 88.928: `USE ARG >name` where the caller did not pass a variable
    /// reference. `position` is 1-based; `found` is the argument's own
    /// **rendered value**.
    pub(crate) fn not_a_variable_reference(position: usize, found: &[u8]) -> Raised {
        Raised::syntax(
            88,
            928,
            vec![position.to_string().into_bytes(), found.to_vec()],
        )
    }

    /// 88.931: `USE ARG >name` where the caller omitted that position
    /// entirely. `position` is 1-based.
    pub(crate) fn variable_reference_omitted(position: usize) -> Raised {
        Raised::syntax(88, 931, vec![position.to_string().into_bytes()])
    }

    /// 88.929: `USE ARG >name` where the target is a **stem** and the caller
    /// passed a reference to a **simple** variable.
    pub(crate) fn not_a_stem_variable_reference(position: usize, reference: &[u8]) -> Raised {
        Raised::syntax(
            88,
            929,
            vec![position.to_string().into_bytes(), reference.to_vec()],
        )
    }

    /// 88.930: the mirror of [`not_a_stem_variable_reference`] -- the target
    /// is a **simple** variable and the caller passed a **stem** reference.
    ///
    /// [`not_a_stem_variable_reference`]: Self::not_a_stem_variable_reference
    pub(crate) fn not_a_simple_variable_reference(position: usize, reference: &[u8]) -> Raised {
        Raised::syntax(
            88,
            930,
            vec![position.to_string().into_bytes(), reference.to_vec()],
        )
    }

    /// 98.995: `USE ARG >name` whose target is not currently unset. `name` is
    /// the target's own spelling.
    pub(crate) fn variable_reference_not_uninitialised(name: &[u8]) -> Raised {
        Raised::syntax(98, 995, vec![name.to_vec()])
    }

    /// 98.992: `EXPOSE` outside a method invocation. No substitutions.
    pub(crate) fn expose_outside_method() -> Raised {
        Raised::syntax(98, 992, Vec::new())
    }

    /// 99.911: `GUARD` outside a method invocation. No substitutions.
    pub(crate) fn guard_outside_method() -> Raised {
        Raised::syntax(99, 911, Vec::new())
    }

    /// 99.919: `REPLY` outside a method invocation. No substitutions.
    pub(crate) fn reply_outside_method() -> Raised {
        Raised::syntax(99, 919, Vec::new())
    }

    /// 98.947: `FORWARD` outside a method invocation. No substitutions.
    pub(crate) fn forward_outside_method() -> Raised {
        Raised::syntax(98, 947, Vec::new())
    }

    /// 98.946: a `FORWARD ARGUMENTS` value `requestArray` cannot answer as a
    /// single-dimensional array. No substitutions.
    pub(crate) fn forward_arguments() -> Raised {
        Raised::syntax(98, 946, Vec::new())
    }

    /// 98.939: a `RAISE SYNTAX ... ADDITIONAL` value `requestArray` cannot
    /// answer as a single-dimensional array. No substitutions.
    pub(crate) fn syntax_additional() -> Raised {
        Raised::syntax(98, 939, Vec::new())
    }

    /// 98.935: a second `REPLY` in one method invocation. No substitutions.
    pub(crate) fn reply_twice() -> Raised {
        Raised::syntax(98, 935, Vec::new())
    }

    /// 98.936: `RETURN` with a value after a `REPLY`. No substitutions.
    pub(crate) fn return_after_reply() -> Raised {
        Raised::syntax(98, 936, Vec::new())
    }

    /// 98.937: `EXIT` with a value after a `REPLY`. No substitutions.
    pub(crate) fn exit_after_reply() -> Raised {
        Raised::syntax(98, 937, Vec::new())
    }

    /// 98.993: `USE LOCAL` as the first instruction executed of a top-level
    /// program. No substitutions.
    pub(crate) fn use_local_outside_method() -> Raised {
        Raised::syntax(98, 993, Vec::new())
    }

    /// 99.910: `USE LOCAL` anywhere other than the first instruction executed
    /// of a top-level program. No substitutions.
    pub(crate) fn use_local_not_first() -> Raised {
        Raised::syntax(99, 910, Vec::new())
    }

    /// 29.1: an `ADDRESS` environment name longer than the platform's limit.
    pub(crate) fn environment_name_too_long(limit: usize, found: &[u8]) -> Raised {
        Raised::syntax(29, 1, vec![limit.to_string().into_bytes(), found.to_vec()])
    }

    /// 88.913: a method argument that is named is not a single-dimensional
    /// array. The substitution is that name.
    pub(crate) fn argument_not_single_dimensional(argument: &str) -> Raised {
        Raised::syntax(88, 913, vec![argument.as_bytes().to_vec()])
    }

    /// 98.913: an argument that is numbered rather than named is not a
    /// single-dimensional array. The substitution is the value's own string
    /// value.
    pub(crate) fn object_not_single_dimensional(found: &[u8]) -> Raised {
        Raised::syntax(98, 913, vec![found.to_vec()])
    }
}

/// Converts a `correxxt-num` arithmetic failure into a `Raised`.
impl From<ArithError> for Raised {
    fn from(error: ArithError) -> Raised {
        // `additional()` and `sub_code()` both borrow, so either can run
        // first; ordered to match the doc comment's own telling.
        let additional = error.additional();
        let (number, sub) = error.sub_code();
        Raised::syntax(number, sub, into_substitutions(additional))
    }
}

impl Raised {
    /// A `correxxt-num` `FORMAT` or `TRUNC` failure as raised for the operand
    /// whose string value is `given`.
    pub(crate) fn format_oversize(error: FormatError, given: &[u8]) -> Raised {
        let (number, sub) = error.sub_code();
        let additional = match error.width() {
            Some(width) => vec![given.to_vec(), width.to_string().into_bytes()],
            None => Vec::new(),
        };
        Raised::syntax(number, sub, additional)
    }
}

/// Converts a `correxxt-parse` translation failure into the condition raised for
/// it.
/// ```text
///      2 *-* do forever then
///      2 *-* interpret "do forever then"
/// Error 27 running /abs/p1.rex line 2:  <text of 27>
/// Error 27.901:  <text of 27.901, naming THEN>
/// ```
impl From<&ParseError> for Raised {
    fn from(error: &ParseError) -> Raised {
        Raised::syntax(error.code(), error.sub(), error.inserts().to_vec())
    }
}

impl Raised {
    /// The condition `error` raises in `source`, positioned at `line`, and the
    /// text of the clause its traceback line echoes.
    pub(crate) fn parse_failure(
        error: &ParseError,
        source: &ProgramSource,
        line: usize,
    ) -> (Raised, Vec<u8>) {
        let mut raised = Raised::from(error);
        raised.position = u32::try_from(line).unwrap_or(0);
        let text = source.join_span(error.clause());
        debug_assert!(
            text.is_some(),
            "a parse error's clause lies inside its source"
        );
        (raised, text.map(Cow::into_owned).unwrap_or_default())
    }
}

/// What a clause can produce instead of a value: a construct this crate does
/// not implement (`Loud`), a real Rexx condition (`Raised`), an `EXIT`
/// travelling through an expression (`Exited`), or a harness bound the run
/// outlived (`Deadline`). `step` and everything above it propagate this
/// rather than any one alone, since a clause containing an expression can
/// fail more than one way.
#[derive(Debug)]
pub(crate) enum Failure {
    /// **Boxed, and that is a measurement rather than a habit.** This variant
    /// is what sets `Failure`'s width, and `Failure` is the error half of
    /// `Result<ObjRef, Failure>`, the shape an expression answers in. Unboxed,
    /// `Loud` is 24 bytes and that `Result` is 24, which travels through a
    /// stack slot; boxed, both are 16, which is two registers. Measured with
    /// `perf stat -e instructions:u` over `bench/programs`: `strings` -1.00%,
    /// `varlookup` -0.77%, `emptyloop` -0.62%, the pinned `rexxcps` -0.58%,
    /// `compound` -0.54%, `arith` -0.18% -- one direction on every axis, which
    /// is what separates this from the +-0.5% a relayout moves things by.
    Loud(Box<Loud>),
    Raised(Box<Raised>),
    /// **Not a failure**: `EXIT`, or code falling off the end of its source,
    /// on its way out through a call that answers a value
    /// (`r[instr.exit.program]`). `CALL` carries the same event as an
    /// `Ok(Ended::Exited)`, since `Flow` and `Ended` have room for it; a call
    /// that answers a plain `ObjRef` has none, so the event travels as this
    /// `Err` and a `?` passes it on like any failure.
    ///
    /// It is constructed where such a call meets its callee's
    /// `Ended::Exited`: a function call's value (`function_value`,
    /// `run/call.rs`), a native method that runs a `::ROUTINE`
    /// (`Interp::begin_installed_routine`, `install.rs`), and a native
    /// callback that calls a label (`Interp::call_back`,
    /// `dispatch/library/pool.rs`).
    ///
    /// Code that reads it treats it as an exit and not as a failure. The end
    /// of a `::ROUTINE`'s or a method's activation turns it into a return of
    /// its value, since `EXIT` there ends only that unit
    /// (`r[instr.exit.unit]`), and a started activity's run answers its value.
    /// A `CATCH` never takes it. The termination exit, stream-close
    /// settlement and a replaced send's settlement run as they do after an
    /// `Ok`, a traced exit shows its value as a return's, and the collector's
    /// roots and a pending `FINALLY` hold its value.
    /// `execute` (`lib.rs`) maps it to the exit code as it maps `Ok(value)`,
    /// with no report.
    Exited(Option<ObjRef>),
    /// The run outlived the deadline its [`Invocation`](crate::Invocation)
    /// set, and is being abandoned at a clause boundary
    /// ([`Deadline`](crate::clause::Deadline), whose own doc has what that
    /// bound does and does not reach).
    Deadline,
    /// The running activity's slice is over, at a clause boundary of a root
    /// driver with nothing pinning it; the op that counted the clause turns
    /// it into the driver's exit before the clause begins.
    Slice,
}

impl From<Loud> for Failure {
    fn from(loud: Loud) -> Failure {
        Failure::Loud(Box::new(loud))
    }
}

impl From<Raised> for Failure {
    fn from(raised: Raised) -> Failure {
        Failure::Raised(Box::new(raised))
    }
}

impl Failure {
    /// Whether a native call this left re-raises it in its caller: any SYNTAX
    /// condition, one its boundary raised for itself
    /// ([`Delivery::lineless`]) too: an argument refusal is trapped by the
    /// activation and re-raised by `checkConditions` like any other error.
    pub(crate) fn reraised_by_native_call(&self) -> bool {
        matches!(self, Failure::Raised(raised) if raised.condition == "SYNTAX")
    }
}

/// Where a failing clause was found -- `Activity::failure_site`'s own type
/// (`lib.rs`), and what `run.rs`'s `record_failure_site` fills in.
#[derive(Clone)]
pub(crate) enum FailureSite {
    /// A level whose failing clause is source text, echoed under its own
    /// line number.
    Clause {
        line: usize,
        text: Vec<u8>,
        /// Spaces to prefix `text` with on the echo line: the clause's nesting
        /// depth, computed statically from the AST (`run/indent.rs`'s
        /// `static_indent`), never carried on a running counter.
        indent: usize,
    },
    /// A level whose `running <name> line <n>` span names something other
    /// than the running program's path, `name` being what it names.
    Named {
        line: usize,
        indent: usize,
        text: Vec<u8>,
        name: Vec<u8>,
    },
    /// A level with no source clause of its own: a native method
    /// activation, whose whole echo line is a catalogue entry
    /// ([`Raised::compiled_method_line`]) carrying its own blank
    /// line-number field, `*-*` marker and text.
    Rendered { text: Vec<u8> },
    /// A native level that reported the condition itself, rendered as
    /// [`FailureSite::Rendered`] is, and the topmost level with a package: the
    /// major line names `name`, that package, with no line, because the
    /// `POSITION` is taken from that frame and a native frame has none.
    Packaged { text: Vec<u8>, name: Vec<u8> },
    /// The level a kept condition object was raised again in, which echoes
    /// nothing and whose line and `name` the report names; no level it leaves
    /// records a site. With no line, for an object with no `POSITION`, the
    /// major line names `name` with no line, as for a [`FailureSite::Packaged`]
    /// level.
    Reraised {
        line: Option<usize>,
        name: Option<Vec<u8>>,
    },
}

impl FailureSite {
    /// Turns a level that names a line or a package into its echoed line
    /// alone, so that it is not the line the report names.
    pub(crate) fn render(&mut self) {
        if let FailureSite::Packaged { text, .. } = self {
            *self = FailureSite::Rendered {
                text: std::mem::take(text),
            };
        } else if self.line().is_some() && !matches!(self, FailureSite::Reraised { .. }) {
            let mut text = Vec::new();
            self.push_trace_line(&mut text);
            *self = FailureSite::Rendered { text };
        }
    }

    /// The source line this site echoes under, or `None` for a site that has
    /// no clause of its own.
    pub(crate) fn line(&self) -> Option<usize> {
        match self {
            FailureSite::Clause { line, .. } | FailureSite::Named { line, .. } => Some(*line),
            FailureSite::Reraised { line, .. } => *line,
            FailureSite::Rendered { .. } | FailureSite::Packaged { .. } => None,
        }
    }

    /// Whether this site decides the major line's `running <name> line <n>`
    /// span: it has a line, or it is a [`FailureSite::Packaged`] or
    /// [`FailureSite::Reraised`] level.
    pub(crate) fn positions(&self) -> bool {
        self.line().is_some()
            || matches!(
                self,
                FailureSite::Packaged { .. } | FailureSite::Reraised { .. }
            )
    }

    /// Whether this site, deciding the major line, names no line: a
    /// [`FailureSite::Packaged`] level, or a kept object with no `POSITION`
    /// raised again.
    fn lineless(&self) -> bool {
        matches!(
            self,
            FailureSite::Packaged { .. } | FailureSite::Reraised { line: None, .. }
        )
    }

    /// This site with its text echoed at `indent` spaces, where it has text
    /// of its own.
    pub(crate) fn at_indent(mut self, to: usize) -> FailureSite {
        if let FailureSite::Clause { indent, .. } | FailureSite::Named { indent, .. } = &mut self {
            *indent = to;
        }
        self
    }

    /// What a [`FailureSite::Named`] reports in place of the program's path,
    /// or `None` for a site whose level reports that path.
    pub(crate) fn reported_name(&self) -> Option<&[u8]> {
        match self {
            FailureSite::Named { name, .. } => Some(name),
            FailureSite::Reraised { name, .. } => name.as_deref(),
            FailureSite::Packaged { name, .. } => Some(name),
            FailureSite::Clause { .. } | FailureSite::Rendered { .. } => None,
        }
    }

    /// This level's traceback line, as the report echoes it, without the
    /// line end.
    pub(crate) fn push_trace_line(&self, out: &mut Vec<u8>) {
        match self {
            // A clause's own text keeps a line end it holds: measured, an
            // `INTERPRET` string failing 13.1 at its `'0a'x` echoes it.
            FailureSite::Clause { line, text, indent }
            | FailureSite::Named {
                line, text, indent, ..
            } => {
                // The clause's own bytes: a frame's `TRACELINE` and a
                // `TRACEBACK` entry keep them, and a report shows them as
                // `?` when it writes them (`r[class.stackframe.traceline.bytes]`).
                crate::trace::push_clause_bytes(out, *line, *indent, text);
                out.pop();
            }
            FailureSite::Rendered { text } | FailureSite::Packaged { text, .. } => {
                out.extend_from_slice(text);
                while out.last() == Some(&b'\n') {
                    out.pop();
                }
            }
            FailureSite::Reraised { .. } => {}
        }
    }

    /// The clause text a [`FailureSite::Clause`] echoes, or the whole
    /// rendered line of a [`FailureSite::Rendered`].
    #[cfg(test)]
    pub(crate) fn text(&self) -> &[u8] {
        match self {
            FailureSite::Clause { text, .. } | FailureSite::Named { text, .. } => text,
            FailureSite::Rendered { text } | FailureSite::Packaged { text, .. } => text,
            FailureSite::Reraised { .. } => &[],
        }
    }

    /// The spaces a [`FailureSite::Clause`]'s text is prefixed with, or
    /// `None` for a rendered site, whose line carries its own leading blanks.
    #[cfg(test)]
    pub(crate) fn indent(&self) -> Option<usize> {
        match self {
            FailureSite::Clause { indent, .. } | FailureSite::Named { indent, .. } => Some(*indent),
            FailureSite::Rendered { .. }
            | FailureSite::Packaged { .. }
            | FailureSite::Reraised { .. } => None,
        }
    }
}

/// The levels a failure has left. A copy shares them, and costs the same
/// however many there are: a condition that every level takes and passes on is
/// copied at each of them.
#[derive(Clone, Default)]
pub(crate) struct FailureSites {
    outermost: Option<Rc<LeftLevel>>,
    len: usize,
    /// How many of the innermost [`FailureSites::render`] is done with.
    rendered: usize,
}

struct LeftLevel {
    site: FailureSite,
    /// The level left before this one.
    inner: Option<Rc<LeftLevel>>,
}

impl FailureSites {
    pub(crate) fn push(&mut self, site: FailureSite) {
        let inner = self.outermost.take();
        self.outermost = Some(Rc::new(LeftLevel { site, inner }));
        self.len += 1;
    }

    /// Takes off the outermost level.
    fn pop(&mut self) -> Option<FailureSite> {
        let (site, inner) = match Rc::try_unwrap(self.outermost.take()?) {
            Ok(level) => (level.site, level.inner),
            Err(shared) => (shared.site.clone(), shared.inner.clone()),
        };
        self.outermost = inner;
        self.len -= 1;
        Some(site)
    }

    pub(crate) fn clear(&mut self) {
        *self = FailureSites::default();
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Turns every level into its echoed line alone ([`FailureSite::render`]).
    pub(crate) fn render(&mut self) {
        let mut fresh = Vec::new();
        while self.len > self.rendered
            && let Some(mut site) = self.pop()
        {
            site.render();
            fresh.push(site);
        }
        self.extend(fresh.into_iter().rev());
        self.rendered = self.len;
    }

    /// The levels, outermost first.
    pub(crate) fn inward(&self) -> impl Iterator<Item = &FailureSite> {
        std::iter::successors(self.outermost.as_deref(), |level| level.inner.as_deref())
            .map(|level| &level.site)
    }

    /// The levels, innermost first.
    pub(crate) fn outward(&self) -> Vec<&FailureSite> {
        let mut sites: Vec<&FailureSite> = self.inward().collect();
        sites.reverse();
        sites
    }
}

/// Lets go of the levels one by one: there can be more of them than the native
/// stack has room for.
impl Drop for FailureSites {
    fn drop(&mut self) {
        while let Some(mut level) = self.outermost.take().and_then(Rc::into_inner) {
            self.outermost = level.inner.take();
        }
    }
}

impl Extend<FailureSite> for FailureSites {
    fn extend<T: IntoIterator<Item = FailureSite>>(&mut self, sites: T) {
        for site in sites {
            self.push(site);
        }
    }
}

impl FromIterator<FailureSite> for FailureSites {
    fn from_iter<T: IntoIterator<Item = FailureSite>>(sites: T) -> FailureSites {
        let mut levels = FailureSites::default();
        levels.extend(sites);
        levels
    }
}

/// Innermost first.
impl IntoIterator for FailureSites {
    type Item = FailureSite;
    type IntoIter = std::iter::Rev<std::vec::IntoIter<FailureSite>>;

    fn into_iter(mut self) -> Self::IntoIter {
        let mut sites = Vec::with_capacity(self.len);
        while let Some(site) = self.pop() {
            sites.push(site);
        }
        sites.into_iter().rev()
    }
}

/// Where the failing clause is, which is everything the report needs from
/// outside this module.
pub(crate) struct ClauseSite<'a> {
    /// The program's path **as printed**, absolute: the major line carries the
    /// full path, and `correxxt-oracle`'s `normalize` masks the cwd, so an
    /// absolute path is comparable across machines.
    pub(crate) path: &'a [u8],
    /// One entry per activation-like level the condition escaped through,
    /// **innermost first**.
    /// ```text
    ///      2 *-* say 2 & 1
    ///      2 *-* interpret "say 2 & 1"
    /// ```
    pub(crate) sites: &'a [FailureSite],
}

impl Raised {
    /// `256 - major`, the whole rule.
    pub(crate) fn exit_code(&self) -> i32 {
        256 - i32::from(self.number)
    }

    /// The lines a pause prints for a condition its own typed line raised:
    /// the debug prefix (101.4) and then the same major and sub text the
    /// report would carry, as the error of a `1/0` typed at a stop shows: the
    /// prefix, `42:` and the text of 42, then the same with `42.3`. Nothing
    /// takes a condition the line raised (`r[instr.catch.trace]`), so a thrown
    /// one shows as the error it is reported as (`r[instr.throw.untrapped]`).
    pub(crate) fn debug_error_lines(&self) -> Vec<Vec<u8>> {
        let this = self.uncaught();
        let this = this.as_ref();
        let prefix = message_text(correxxt_inventory::errors::E101_4, []);
        let mut lines = Vec::new();
        let mut major = prefix.clone();
        major.extend_from_slice(format!(" {}:   ", this.number).as_bytes());
        major.extend_from_slice(&this.message(this.number, 0));
        lines.push(major);
        if this.sub != 0 {
            let mut sub = prefix;
            sub.extend_from_slice(format!(" {}.{}:  ", this.number, this.sub).as_bytes());
            sub.extend_from_slice(&this.message(this.number, this.sub));
            lines.push(sub);
        }
        lines
    }

    /// The exact bytes written to stderr for this condition.
    /// ```text
    ///      4 *-* end
    /// Error 7 running /abs/path/f.rex line 4:  <text of 7>
    /// Error 7.3:  <text of 7.3>
    /// ```
    pub(crate) fn report(&self, site: &ClauseSite<'_>) -> Vec<u8> {
        let mut out = Vec::new();
        for line in self.report_lines(site) {
            out.extend_from_slice(&line);
            out.push(b'\n');
        }
        out
    }

    /// [`Raised::report`] as the lines written one at a time, each without its
    /// line end. A line keeps a line end its echo or substitution holds.
    pub(crate) fn report_lines(&self, site: &ClauseSite<'_>) -> Vec<Vec<u8>> {
        let mut lines = Vec::new();
        // `push_clause` owns the 40-column clamp, the six-wide line field and
        // the indent; this loop owns only the order.
        for entry in site.sites {
            match entry {
                FailureSite::Clause { line, text, indent }
                | FailureSite::Named {
                    line, text, indent, ..
                } => {
                    let mut out = Vec::new();
                    crate::trace::push_clause(&mut out, *line, *indent, text);
                    out.pop();
                    lines.push(out);
                }
                // Already a whole line, `*-*` marker and blank line-number
                // field included, straight from the catalogue.
                FailureSite::Rendered { text } | FailureSite::Packaged { text, .. } => {
                    lines.push(text.clone());
                }
                FailureSite::Reraised { .. } => {}
            }
        }
        // The innermost *clause* entry's line. A report with no level that
        // decides it, no level at all as for a body refused before its first
        // clause or only `Rendered` ones as for a native method started on
        // its own, names no program or line, as a condition with no
        // `POSITION` is displayed; measured on a started native method. A
        // `Rendered` entry is skipped rather than counted: it has no line of
        // its own, and the sending clause's line is reported above it. **The
        // innermost line-bearing entry decides the name as well as the
        // number.** A frame in a package with no source reports that package
        // where a program reports its path -- `say .Validate~number('LENGTH',
        // 'abc')` is `Error 88 running REXX line 3700` where the same failure
        // in a program's own clause names the program's file. A `Rendered`
        // entry decides neither, for the reason its own doc gives. A `Packaged`
        // level decides both too, and names no line.
        let innermost = site.sites.iter().find(|entry| entry.positions());
        let line = innermost.and_then(FailureSite::line);
        let named: &[u8] = if self.delivery.internal_package && !self.delivery.lineless {
            b"REXX"
        } else {
            innermost
                .and_then(FailureSite::reported_name)
                .unwrap_or(site.path)
        };
        // `RAISE PROPAGATE` drops the position span and nothing else
        // (`Delivery::positionless`). Measured against the same program with
        // and without the `raise propagate`: the echo lines, the sub line and
        // the exit code are identical, and only ` running <path> line <n>`
        // goes.
        // The frame is message 101.0 with the number, the program and the
        // line; without a line it is 101.1, the number, 101.2 and the
        // program, and without a position 101.1 and the number, each ended by
        // a colon (`r[conv.error.text]`).
        let number = self.number.to_string().into_bytes();
        let mut out = if self.delivery.positionless || innermost.is_none() {
            let mut out = message_text(correxxt_inventory::errors::E101_1, []);
            out.push(b' ');
            out.extend_from_slice(&number);
            out.push(b':');
            out
        } else if innermost.is_some_and(FailureSite::lineless) {
            let mut out = message_text(correxxt_inventory::errors::E101_1, []);
            out.push(b' ');
            out.extend_from_slice(&number);
            out.push(b' ');
            out.extend_from_slice(&message_text(correxxt_inventory::errors::E101_2, []));
            out.push(b' ');
            out.extend_from_slice(named);
            out.push(b':');
            out
        } else {
            message_text(
                correxxt_inventory::errors::E101_0,
                [
                    number,
                    named.to_vec(),
                    line.unwrap_or(0).to_string().into_bytes(),
                ],
            )
        };
        out.extend_from_slice(b"  ");
        out.extend_from_slice(&self.message(self.number, 0));
        lines.push(out);
        // **Sub `0` prints no second line at all**, measured: `raise syntax
        // 40` gives the major line and stops, where `raise syntax 40.4`
        // gives both. Reachable only through `RAISE`.
        if self.sub != 0 {
            let mut out = format!("Error {}.{}:  ", self.number, self.sub).into_bytes();
            out.extend_from_slice(&self.message(self.number, self.sub));
            lines.push(out);
        }
        // Each line goes through the trace-output display, which sanitises it.
        // That covers the clause echoes too, which carry the program's own
        // source: a raw `0x01` inside a source literal echoes as `?`.
        for line in &mut lines {
            displayable(line);
        }
        lines
    }

    /// One catalogue entry with this error's substitutions applied.
    pub(crate) fn message(&self, major: u16, sub: u16) -> Vec<u8> {
        match correxxt_inventory::errors::lookup(major, sub) {
            Some(entry) => substitute(entry.text, &self.additional),
            None => format!("<no message {major}.{sub} in the catalogue>").into_bytes(),
        }
    }
}

/// `text` as a traceback line with no source clause: the blank six-wide
/// line-number column, a blank and the `*-*` marker that a clause line has,
/// then `text` (`r[class.stackframe.builtin]`).
fn built_in_frame_line(text: Vec<u8>) -> Vec<u8> {
    let mut line = b"       *-* ".to_vec();
    line.extend_from_slice(&text);
    line
}

/// The catalogue text of `msg` with exactly its inserts.
pub(crate) fn message_text<const N: usize>(
    msg: correxxt_inventory::errors::Msg<N>,
    inserts: [Substitution; N],
) -> Vec<u8> {
    let (major, sub) = msg.code();
    match correxxt_inventory::errors::lookup(major, sub) {
        Some(entry) => substitute(entry.text, &inserts),
        None => format!("<no message {major}.{sub} in the catalogue>").into_bytes(),
    }
}

/// Replaces `&1`, `&2`, ... with the raiser's substitution values.
fn substitute(text: &str, values: &[Substitution]) -> Vec<u8> {
    correxxt_inventory::errors::substitute(text, values)
}

/// The rule for putting arbitrary Rexx bytes on a report line.
/// ```text
/// rendered as ?  :  00-08  0b-0c  0e-1f
/// rendered raw   :  09-0a  0d     20-ff
/// ```
pub(crate) fn displayable(bytes: &mut [u8]) {
    for byte in bytes {
        if *byte < 0x20 && !matches!(*byte, b'\t' | b'\n' | b'\r') {
            *byte = b'?';
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use correxxt_inventory::errors::expand;

    #[test]
    fn a_parse_errors_inserts_render_the_same_secondary_line_through_raised() {
        let error = ParseError::raise(
            correxxt_inventory::errors::E36_901,
            0,
            [b"5".to_vec(), vec![0x80]],
        );
        let raised = Raised::from(&error);
        assert_eq!(raised.message(36, 901), error.message());
        assert_eq!(raised.additional, error.inserts());
    }

    /// Levels added after a [`FailureSites::render`] are rendered by the next
    /// one, which leaves the others where they are, and a copy taken before
    /// keeps its own.
    #[test]
    fn only_the_levels_since_the_last_render_are_rendered() {
        let rendered = |sites: &FailureSites| {
            let sites = sites.outward();
            let count = |site: &&&FailureSite| matches!(site, FailureSite::Rendered { .. });
            (sites.iter().filter(count).count(), sites.len())
        };
        let mut sites: FailureSites = one(1, b"nop", 0).into_iter().collect();
        sites.render();
        let first = sites.clone();
        sites.extend(one(2, b"say", 0));
        let unrendered = sites.clone();
        sites.render();
        assert_eq!(rendered(&sites), (2, 2));
        assert_eq!(rendered(&unrendered), (1, 2));
        let inner = sites
            .outermost
            .as_ref()
            .and_then(|level| level.inner.as_ref());
        assert!(Rc::ptr_eq(
            inner.unwrap(),
            first.outermost.as_ref().unwrap()
        ));
        sites.clear();
        sites.extend(one(3, b"nop", 0));
        sites.render();
        assert_eq!(rendered(&sites), (1, 1));
    }

    /// Dropping more levels than the stack has room for frames ends, whether a
    /// copy shares some of them or not.
    #[test]
    fn many_levels_are_dropped() {
        let mut sites = FailureSites::default();
        for line in 1..=300_000 {
            sites.extend(one(line, b"", 0));
        }
        let shared = sites.clone();
        sites.extend(one(0, b"", 0));
        drop(sites);
        assert_eq!(shared.len(), 300_000);
        let lines = shared.outward().into_iter().filter_map(FailureSite::line);
        assert!(lines.eq(1..=300_000));
        drop(shared);
    }

    /// One `FailureSite`, for the tests that predate the stack.
    fn one(line: usize, text: &[u8], indent: usize) -> Vec<FailureSite> {
        vec![FailureSite::Clause {
            line,
            text: text.to_vec(),
            indent,
        }]
    }

    /// The 7.3 transcript, captured with `cat -A` so the trailing bytes are
    /// exact and not a guess.
    #[test]
    fn the_7_3_report_matches_the_oracle_byte_for_byte() {
        let raised = Raised::syntax(7, 3, vec![]);
        let sites = one(4, b"end", 0);
        let site = ClauseSite {
            path: b"/abs/path/f.rex",
            sites: &sites,
        };
        assert_eq!(
            String::from_utf8(raised.report(&site)).unwrap(),
            expand(
                "     4 *-* end\n\
             Error 7 running /abs/path/f.rex line 4:  ⟨7⟩\n\
             Error 7.3:  ⟨7.3⟩\n"
            )
        );
        assert_eq!(raised.exit_code(), 249);
    }

    /// The frame of the report's first line is message 101.0 with the error
    /// number, the program and the line as its inserts
    /// (`r[conv.error.text]` specifies the frame).
    #[test]
    fn the_reports_frame_is_message_101_0() {
        let raised = Raised::syntax(7, 3, vec![]);
        let sites = one(4, b"end", 0);
        let site = ClauseSite {
            path: b"/abs/path/f.rex",
            sites: &sites,
        };
        let report = String::from_utf8(raised.report(&site)).unwrap();
        let frame = expand("⟨101.0¦7¦/abs/path/f.rex¦4⟩");
        let major = report.lines().nth(1).expect("the major line");
        assert!(
            major.starts_with(&format!("{frame}  ")),
            "{major:?} does not start with {frame:?}"
        );
    }

    /// A substituted message, and a clause echo that keeps its trailing space.
    #[test]
    fn a_substituted_message_and_a_clause_echo_that_keeps_its_trailing_space() {
        let raised = Raised::not_logical(b"x");
        let sites = one(12, b"if 'x' ", 0);
        let site = ClauseSite {
            path: b"/abs/w.rex",
            sites: &sites,
        };
        let report = String::from_utf8(raised.report(&site)).unwrap();
        assert_eq!(
            report,
            expand(
                "    12 *-* if 'x' \n\
             Error 34 running /abs/w.rex line 12:  ⟨34⟩\n\
             Error 34.901:  ⟨34.901¦x⟩\n"
            )
        );
        assert_eq!(raised.exit_code(), 222);
    }

    /// The line number is right-aligned in a six-character field, shown at one,
    /// two and three digits: ` 4`, ` 12`, ` 105`.
    #[test]
    fn the_line_number_field_is_six_wide() {
        for (line, expected) in [(4usize, "     4"), (12, "    12"), (105, "   105")] {
            let sites = one(line, b"nop", 0);
            let site = ClauseSite {
                path: b"/p",
                sites: &sites,
            };
            let report = Raised::syntax(7, 3, vec![]).report(&site);
            let first = String::from_utf8(report).unwrap();
            let first = first.lines().next().unwrap().to_string();
            assert_eq!(&first[..6], expected, "line {line}");
        }
    }

    /// `256 - major`, over every major the interpreter raises.
    #[test]
    fn the_exit_code_is_256_minus_the_major() {
        for (major, sub, rc) in [
            (7u16, 3u16, 249i32),
            (11, 1, 245),
            (24, 901, 232),
            (25, 11, 231),
            (26, 5, 230),
            (28, 3, 228),
            (33, 1, 223),
            (34, 1, 222),
            (41, 1, 215),
            (42, 3, 214),
            (98, 913, 158),
        ] {
            assert_eq!(
                Raised::syntax(major, sub, vec![]).exit_code(),
                rc,
                "{major}"
            );
        }
    }

    /// Every raiser family has catalogue text for both its lines.
    #[test]
    fn every_measured_family_has_catalogue_text() {
        for (major, sub) in [
            (7u16, 3u16),
            (11, 1),
            (24, 1),
            (24, 901),
            (25, 11),
            (26, 2),
            (26, 3),
            (26, 5),
            (26, 6),
            (26, 8),
            (33, 1),
            (34, 1),
            (34, 2),
            (34, 3),
            (34, 4),
            (28, 1),
            (28, 2),
            (28, 3),
            (28, 4),
            (28, 5),
            (34, 6),
            (34, 901),
            (41, 1),
            (42, 3),
            (42, 901),
            (98, 913),
        ] {
            for (m, s) in [(major, 0), (major, sub)] {
                let entry = correxxt_inventory::errors::lookup(m, s)
                    .unwrap_or_else(|| panic!("no catalogue entry for {m}.{s}"));
                assert!(!entry.text.is_empty(), "{m}.{s} has empty text");
            }
        }
    }

    /// A substitution value containing `&1` is not re-substituted.
    #[test]
    fn a_substitution_value_containing_an_ampersand_digit_is_left_alone() {
        let raised = Raised::nonnumeric(b"&1");
        assert_eq!(raised.message(41, 1), expand("⟨41.1¦&1⟩").as_bytes());
    }

    /// An `&` that is not a substitution, and a missing value, both pass
    /// through rather than being swallowed.
    #[test]
    fn a_bare_ampersand_and_a_missing_value_pass_through() {
        assert_eq!(substitute("a & b", &[]), b"a & b");
        assert_eq!(substitute("x &1 y", &[]), b"x &1 y");
        assert_eq!(substitute("&1 and &2", &[b"one".to_vec()]), b"one and &2");
    }

    /// A catalogue miss renders visibly instead of panicking or rendering
    /// empty: the error path is the worst place to abort, since it would turn
    /// a reportable condition into a crash.
    #[test]
    fn a_catalogue_miss_is_visible_rather_than_silent() {
        let raised = Raised::syntax(999, 999, vec![]);
        assert_eq!(
            raised.message(999, 999),
            b"<no message 999.999 in the catalogue>"
        );
    }

    /// `site.indent` prefixes the clause echo with that many spaces, and
    /// nothing else on the report moves.
    #[test]
    fn the_indent_field_prefixes_the_clause_echo_with_that_many_spaces() {
        let raised = Raised::syntax(42, 3, vec![]);
        let sites = one(2, b"say 1/0", 2);
        let site = ClauseSite {
            path: b"/abs/do1.rex",
            sites: &sites,
        };
        let report = String::from_utf8(raised.report(&site)).unwrap();
        assert_eq!(
            report.lines().next().unwrap(),
            "     2 *-*   say 1/0",
            "two spaces before the clause text, none anywhere else on the line"
        );
    }

    /// One echo line per entry, innermost first, each carrying its
    /// own line and its own absolute indent -- and the major line naming the
    /// **innermost** entry's line, not the outermost.
    #[test]
    fn the_report_echoes_one_line_per_level_innermost_first() {
        let raised = Raised::syntax(42, 3, vec![]);
        let sites = vec![
            FailureSite::Clause {
                line: 8,
                text: b"say 1/0".to_vec(),
                indent: 6,
            },
            FailureSite::Clause {
                line: 3,
                text: b"call sub1".to_vec(),
                indent: 4,
            },
        ];
        let site = ClauseSite {
            path: b"/abs/c2.rex",
            sites: &sites,
        };
        assert_eq!(
            String::from_utf8(raised.report(&site)).unwrap(),
            expand(concat!(
                "     8 *-*       say 1/0\n",
                "     3 *-*     call sub1\n",
                "Error 42 running /abs/c2.rex line 8:  ⟨42⟩\n",
                "Error 42.3:  ⟨42.3⟩\n",
            ))
        );
    }

    /// The clause echo saturates at 40 columns, and the two error lines do
    /// not move when it does.
    #[test]
    fn the_clause_echo_saturates_at_forty_columns() {
        for (indent, expected) in [(36usize, 36usize), (38, 38), (40, 40), (42, 40), (50, 40)] {
            let sites = one(9, b"say 1/0", indent);
            let site = ClauseSite {
                path: b"/p",
                sites: &sites,
            };
            let report = String::from_utf8(Raised::syntax(42, 3, vec![]).report(&site)).unwrap();
            let echo = report.lines().next().unwrap();
            let after_field = &echo[11..];
            assert_eq!(
                after_field.len() - after_field.trim_start().len(),
                expected,
                "indent {indent}"
            );
            assert!(
                report.contains("Error 42 running /p line 9:  "),
                "the clamp moved something other than the echo's indent: {report:?}"
            );
        }
    }

    /// A `ParseError` becomes the SYNTAX condition raised for it, with the
    /// parser's own major and sub and the matching `256 - major` exit code.
    #[test]
    fn a_parse_error_becomes_the_condition_the_oracle_raises() {
        let cases = [
            (
                ParseError::raise(correxxt_inventory::errors::E27_901, 0, [b"TO".to_vec()]),
                (27, 901),
                229,
            ),
            (
                ParseError::raise(correxxt_inventory::errors::E35_929, 0, []),
                (35, 929),
                221,
            ),
        ];
        for (error, code, rc) in cases {
            let raised: Raised = (&error).into();
            assert_eq!((raised.number, raised.sub), code);
            assert_eq!(raised.exit_code(), rc);
        }
    }

    // Instruction-specific raisers live in `run/raised.rs`; this module holds
    // only the ones `eval.rs` also needs.
}
