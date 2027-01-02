#[test]
fn registered_executable_survives_dictionary_mutation_and_collection() {
    for mutation in [
        ".k~define('FOO', .k~method('OTHER'))",
        ".k~define('FOO')",
        ".k~define('FOO', .nil)",
    ] {
        for prefetch in [false, true] {
            let source = format!(
                "m=.k~method('BODY')~copy~~setPrivate~~setUnguarded\n.k~define('FOO',m)\n.local~installed=.k~method('FOO')\ndrop m\n.s~new~go\nexit\n::class k\n::method go\nself~foo\n::method body protected\n{}\n{mutation}\nm=.context~executable\nsay (m == .installed) m~isGuarded m~isPrivate m~isProtected\n::method other\nreturn 17\n::class s subclass k\n",
                if prefetch {
                    "before=.context~executable"
                } else {
                    "nop"
                }
            );
            let outcome = crate::run_program_collect_every_alloc(
                "/identity.rex",
                source.into_bytes(),
                crate::Invocation::none(),
            );
            assert_eq!(outcome.exit_code, 0, "{:?}", outcome);
            assert_eq!(
                outcome.stdout, b"1 0 1 1\n",
                "{mutation}, prefetch={prefetch}"
            );
        }
    }
}

#[test]
fn executing_copies_and_enhanced_metaclass_entries_survive_collection() {
    for (name, source, expected) in [
        (
            "identity",
            include_str!("../../../../../corpus/lang/executing_method_after_redefinition.rex"),
            "0 replace 1 0 1 1\nsame 1\n0 remove 1 0 1 1\nsame 1\n0 hide 1 0 1 1\nsame 1\n1 replace 1 0 1 1\nsame 1\n1 remove 1 0 1 1\nsame 1\n1 hide 1 0 1 1\nsame 1\nBAR 1 1 0 1\nFOO 1 0 1 1\n",
        ),
        (
            "enhanced",
            include_str!("../../../../../corpus/lang/enhanced_metaclass_method_identity.rex"),
            "entry pong 1\ninherited pong 1\nheld 1 1\nlisted 1 1\nfound 1\nheld 1 1\nlisted 1 1\nfound 1\nheld 1 1\nlisted 1 1\nfound 1\nobject 17 1\nordinary ordinary 1\n",
        ),
    ] {
        let outcome = crate::run_program_collect_every_alloc(
            name,
            source.as_bytes().to_vec(),
            crate::Invocation::none(),
        );
        assert_eq!(outcome.exit_code, 0, "{:?}", outcome);
        assert!(outcome.collections > 0, "collection must actually run");
        eprintln!("{name}: {} collections", outcome.collections);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected, "{name}");
    }
}
thread_local! {
    static INLINED_METHODS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn count_inlined_method() {
    INLINED_METHODS.with(|count| count.set(count.get() + 1));
}

#[test]
fn quiet_leaf_methods_inline_and_keep_their_send_results() {
    let before = INLINED_METHODS.with(std::cell::Cell::get);
    let outcome = crate::execute(
        "/leaf.rex",
        br#"
o = .probe~new
do i = 1 to 1500
  saved = answer(o)
  result = 'stale'
  o~empty
  if symbol('result') = 'VAR' then exit 1
end
say saved
.probe~define('ANSWER', 'return 7')
say answer(o)
exit
answer: use arg receiver
  return receiver~answer
::class probe
::method answer
  return 'okay'
::method empty
"#
        .to_vec(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(outcome.stdout, b"okay\n7\n");
    let inlined = INLINED_METHODS.with(std::cell::Cell::get) - before;
    assert!(inlined > 2900, "inlined {inlined} of 3000 leaf sends");
}

#[test]
fn leaf_methods_honor_the_callee_packages_trace() {
    let outcome = crate::execute(
        "/leaf-trace.rex",
        br#"
trace off
o = .probe~new
say o~answer
say o~answer
::options trace r
::class probe
::method answer
  return 'okay'
"#
        .to_vec(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(outcome.stdout, b"okay\nokay\n");
    let trace = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(trace.matches(">I> Method \"ANSWER\"").count(), 2, "{trace}");
    assert_eq!(trace.matches("<I< Method \"ANSWER\"").count(), 2, "{trace}");
}

/// `answer(o)` 2000 times from one send site: what it answers at the end, and
/// how many of the sends needed no activation.
fn repeated_answer(body: &str) -> (String, usize) {
    let before = INLINED_METHODS.with(std::cell::Cell::get);
    let outcome = crate::execute(
        "/leaf-constant.rex",
        format!(
            "o = .probe~new\n\
             do 2000\n\
               answer = o~answer\n\
             end\n\
             if .nil == answer then answer = 'nil object'\n\
             say answer answer~class~id\n\
             ::class probe\n\
             ::method answer\n\
             {body}\n\
             ::class true\n"
        )
        .into_bytes(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{body}: {outcome:?}");
    (
        String::from_utf8(outcome.stdout).expect("the answer is text"),
        INLINED_METHODS.with(std::cell::Cell::get) - before,
    )
}

#[test]
fn a_method_that_returns_a_constant_needs_no_activation() {
    for (body, answer) in [
        ("return 1", "1 String\n"),
        ("return 007", "007 String\n"),
        ("return 1.0", "1.0 String\n"),
        ("return 1e5", "1E5 String\n"),
        ("return 1234567890123", "1234567890123 String\n"),
        ("return .true", "1 String\n"),
        ("return .false", "0 String\n"),
        ("return .nil", "nil object String\n"),
    ] {
        let (said, inlined) = repeated_answer(body);
        assert_eq!(said, answer, "{body}");
        assert!(inlined > 1900, "{body}: inlined {inlined} of 2000 sends");
    }
}

#[test]
fn a_method_whose_answer_is_not_constant_is_entered() {
    for (body, answer) in [
        // A variable without a value, and an environment symbol that the
        // program can give another value.
        ("return one", "ONE String\n"),
        ("return .one", ".ONE String\n"),
        // Too long for a value that needs no allocation.
        ("return 1.23456789", "1.23456789 String\n"),
        ("return -1", "-1 String\n"),
    ] {
        assert_eq!(repeated_answer(body), (answer.to_owned(), 0), "{body}");
    }
}

fn leaf_countdown_visits(body: &str, options: &str) -> (usize, usize) {
    let before = crate::clause::countdown_visits();
    let inlined_before = INLINED_METHODS.with(std::cell::Cell::get);
    let outcome = crate::execute(
        "/leaf-countdown.rex",
        format!(
            "o = .probe~new\n\
             do 5000\n\
               o~answer\n\
             end\n\
             say 'done'\n\
             ::class probe\n\
             ::method answer\n\
             {body}\n\
             {options}"
        )
        .into_bytes(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(outcome.stdout, b"done\n");
    (
        crate::clause::countdown_visits() - before,
        INLINED_METHODS.with(std::cell::Cell::get) - inlined_before,
    )
}

#[test]
fn an_inlined_constant_return_counts_as_one_clause() {
    for body in ["return 'okay'", "return 1", "return .true"] {
        let (inlined, fast_sends) = leaf_countdown_visits(body, "");
        let (ordinary, ordinary_sends) = leaf_countdown_visits(body, "::options digits 9");
        assert!(fast_sends > ordinary_sends + 4900, "{body}: {fast_sends}");
        assert_eq!(inlined, ordinary, "{body}");
    }
}

#[test]
fn an_inlined_empty_method_counts_no_clause() {
    let (inlined, fast_sends) = leaf_countdown_visits("", "");
    let (ordinary, ordinary_sends) = leaf_countdown_visits("", "::options digits 9");
    assert_eq!(fast_sends, ordinary_sends + 5000);
    assert_eq!(inlined, ordinary);
}

#[test]
fn a_literal_return_checks_the_deadline_in_its_own_activation() {
    use super::*;
    use crate::clause::Deadline;
    use std::time::Duration;

    let mut interp = Interp::new();
    let program = Rc::new(crate::loaded::LoadedProgram::from(
        correxxt_parse::parse_program(
            b"return .probe~new\n::class probe\n::method answer\n  return 'okay'\n".to_vec(),
        )
        .expect("the program parses"),
    ));
    let program_id = interp.load_program(Rc::clone(&program));
    interp
        .install_directives(program_id, &program)
        .expect("the class installs");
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
    interp.push_activation(Activation::new(id, program, program_id, plan, frame));
    let receiver = interp
        .run_activation()
        .expect("the caller runs")
        .value()
        .expect("the caller returns an instance");
    interp.roots.activity_mut().push_temp(receiver);

    let memo = Cell::new(None);
    let send = |interp: &mut Interp| {
        interp.begin_send_at(receiver, b"ANSWER", &memo, &[], interp.caller())
    };
    interp.clause_countdown = 2;
    let started = send(&mut interp).expect("the quiet send runs");
    assert!(matches!(started, Started::Ran(Some(_))));
    assert_eq!(interp.clause_countdown, 1);
    assert!(memo.get().is_some());

    // The return clause would run the countdown. Send entry must leave the
    // deadline check for the callee's clause, through ordinary dispatch.
    interp.deadline = Some(Deadline::starting_now(Duration::ZERO));
    let depth = interp.activation_depth();
    let before = crate::clause::countdown_visits();
    let started = send(&mut interp).expect("entry leaves the deadline check to the callee");
    assert!(matches!(started, Started::Entered));
    assert_eq!(interp.activation_depth(), depth + 1);
    assert_eq!(crate::clause::countdown_visits(), before);
    assert!(!interp.deadline_expired());

    assert!(matches!(
        interp.complete_send(started),
        Err(Failure::Deadline)
    ));
    assert!(interp.deadline_expired());
    assert_eq!(crate::clause::countdown_visits(), before + 1);
    assert_eq!(interp.activation_depth(), depth);
}

thread_local! {
    static REUSED_ARGUMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn count_reused_arguments() {
    REUSED_ARGUMENTS.with(|count| count.set(count.get() + 1));
}

/// What `source` prints under the ordinary collector and under one that runs
/// at every allocation, which must agree.
fn said(source: &str) -> String {
    let ran = [
        crate::run_program("/entry.rex", source.into(), crate::Invocation::none()),
        crate::run_program_collect_every_alloc(
            "/entry.rex",
            source.into(),
            crate::Invocation::none(),
        ),
    ]
    .map(|outcome| {
        assert_eq!(outcome.exit_code, 0, "{outcome:?}");
        String::from_utf8(outcome.stdout).expect("the lines are text")
    });
    assert_eq!(ran[0], ran[1]);
    let [said, _] = ran;
    said
}

/// The name a body was last entered under is kept on its plan, and a body
/// two names reach is entered under the one each send used.
#[test]
fn a_body_answers_each_send_with_the_name_it_was_sent() {
    let names = said(
        "m = .method~new('BODY', 'return .context~name')\n\
         .k~define('A', m); .k~define('LONGER', m)\n\
         o = .k~new\n\
         names = ''\n\
         do 3; names = names o~a o~longer o~c o~a; end\n\
         say names\n\
         ::class k\n\
         ::method c\n\
           return .context~name\n",
    );
    assert_eq!(names, " A LONGER C A A LONGER C A A LONGER C A\n");
}

/// A method called in turn with others finds its own plan and a spare
/// argument list, whatever the others were entered with. Read the count in
/// each method so the call needs its argument list even with specialization.
#[test]
fn sends_of_different_methods_in_turn_reuse_their_argument_lists() {
    let before = REUSED_ARGUMENTS.with(std::cell::Cell::get);
    let outcome = crate::execute(
        "/entry.rex",
        b"o = .k~new\n\
          total = 0\n\
          do i = 1 to 500; total = o~outer(i, 1) + o~one(1) + o~none; end\n\
          say total\n\
          ::class k\n\
          ::method outer\n\
            use arg a, b\n\
            if arg() <> 2 then exit 2\n\
            return self~one(a) + b\n\
          ::method one\n\
            use arg a\n\
            if arg() <> 1 then exit 3\n\
            return a + 0\n\
          ::method none\n\
            return arg()\n"
            .to_vec(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.stdout, b"502\n", "{outcome:?}");
    let reused = REUSED_ARGUMENTS.with(std::cell::Cell::get) - before;
    assert!(
        reused > 1400,
        "reused {reused} lists in 1500 sends with one"
    );
}

/// A retained stack frame keeps its copied arguments across later sends.
/// An omitted argument is not the value an earlier call left in its place.
#[test]
fn a_held_argument_list_outlives_later_sends() {
    let lists = said(
        "o = .k~new\n\
         keep = .array~new\n\
         do i = 1 to 3\n\
           keep~append(o~frames(i, i * 10))\n\
           x = o~other(i + 100, i + 200)\n\
           x = o~other(, i + 300)\n\
         end\n\
         do frame over keep\n\
           list = frame~arguments\n\
           say frame~name list~items list[1] list[2]\n\
         end\n\
         say o~other(1, 2) o~other(, 4) o~other(5)\n\
         ::class k\n\
         ::method frames\n\
           return .context~stackFrames[1]\n\
         ::method other\n\
           use arg a, b\n\
           return a b\n",
    );
    assert_eq!(
        lists,
        "FRAMES 2 1 10\nFRAMES 2 2 20\nFRAMES 2 3 30\n1 2 A 4 5 B\n"
    );
}

/// What runs after a `REPLY` reads the arguments its method was entered with,
/// while the sender goes on to send as many arguments to other methods.
/// This checks the still-live replying activation, not a shared ended list.
#[test]
fn a_method_reads_its_own_arguments_after_a_reply() {
    let seen = said(
        "o = .k~new\n\
         do i = 1 to 3\n\
           o~later(i, 'v'i)\n\
           x = o~other('zz', 'yy')\n\
         end\n\
         say o~seen(3)\n\
         ::class k\n\
         ::method init\n\
           expose seen\n\
           seen = .set~new\n\
         ::method later\n\
           reply\n\
           use arg a, b\n\
           self~note(a b)\n\
         ::method note\n\
           expose seen\n\
           use arg what\n\
           seen~put(what)\n\
         ::method seen\n\
           expose seen\n\
           use arg count\n\
           guard on when seen~items = count\n\
           return seen~allItems~sort~toString('l', ',')\n\
         ::method other\n\
           use arg a, b\n\
           return a b\n",
    );
    assert_eq!(seen, "1 v1,2 v2,3 v3\n");
}

/// A package-traced `>I>` comes before the method's first clause, and its
/// `STACKFRAME` has the arguments the method was entered with all the same.
#[test]
fn a_traced_entrys_frame_has_the_methods_arguments() {
    let frames = said(
        "d = .collect~new\n\
         .traceOutput~destination(d)\n\
         o = .t~new\n\
         x = o~m(1, 'two')\n\
         x = o~m(, 'four')\n\
         .traceOutput~destination(.stderr)\n\
         do line over d~seen; say line; end\n\
         exit\n\
         ::options trace l\n\
         ::class t\n\
         ::method m\n\
           use arg a, b\n\
           return b\n\
         ::class collect subclass object\n\
         ::method init\n\
           expose seen\n\
           trace off\n\
           seen = .array~new\n\
         ::method seen\n\
           expose seen\n\
           trace off\n\
           return seen\n\
         ::method lineout\n\
           expose seen\n\
           trace off\n\
           use arg t\n\
           if t['TRACELINE']~pos('>I> Method \"M\"') > 0 then do\n\
             list = t['STACKFRAME']~arguments\n\
             seen~append(list~size list[1] list[2])\n\
           end\n\
           return 0\n",
    );
    assert_eq!(frames, "2 1 two\n2 The NIL object four\n");
}
