/// **A SYNTAX condition object's entries survive the allocations that
/// build it.** Under a collection at every allocation, `MESSAGE`,
/// `ERRORTEXT` and `PROGRAM` read back as under none; the oracle prints
/// the same line. Each of those is long enough to live in the arena, where
/// `CODE` is not, which is why reading `CODE` alone could not see a
/// missing root.
use correxxt_inventory::errors::expand;
#[test]
fn a_syntax_condition_objects_entries_survive_a_collection_at_every_allocation() {
    let text = b"signal on syntax\n\
        y = 1/0\n\
        exit\n\
        syntax:\n\
        c = condition('O')\n\
        say c~code '|' c~message '|' c~errortext '|' (c~program == .context~package~name)\n"
        .to_vec();
    let name = "/tmp/condition_entries.rex";
    let plain = crate::run_program(name, text.clone(), crate::Invocation::none());
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        expand("42.3 | ⟨42.3⟩ | ⟨42⟩ | 1\n")
    );
    let swept = crate::run_program_collect_every_alloc(name, text, crate::Invocation::none());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// The entries come in one order, which depends on the kind of condition, and
/// `STACKFRAMES` and `TRACEBACK` are lists of every level that a program can
/// go on using. Under a collection at every allocation it is all still there.
#[test]
fn a_condition_objects_entries_are_whole_and_in_their_order() {
    let text = b"call syntaxes\n\
        call users\n\
        signal on syntax name here; x = 1 / 0; here: say condition('O')~position; exit\n\
        syntaxes: signal on syntax\n\
        call failing 2\n\
        syntax: call show condition('O'); return\n\
        failing: signal off syntax; if arg(1) > 0 then call failing arg(1) - 1; return 1 / 0\n\
        users: call on user long_condition_name name handler\n\
        call raising\n\
        return\n\
        handler: call show condition('O'); return\n\
        ::routine raising\n\
        raise user long_condition_name description 'why' additional 5 return 7\n\
        ::routine show\n\
        use arg o\n\
        say o~allIndexes~makeString('L', ' ')\n\
        do line over o~traceback; say line~strip; end\n\
        do frame over o~stackframes; say frame~type frame~line frame~traceline~length; end\n\
        index = o~traceback~append('mine')\n\
        say index o~traceback~items o~traceback[index] o~traceback~firstItem~strip\n\
        o~traceback~remove(o~traceback~first)\n\
        say o~traceback~items o~traceback~insert('front', .nil) o~traceback~firstItem\n\
        o~extra = 'one more'; o~description = 'other'\n\
        say o~items o~extra o~description o~hasIndex('RC') o~position\n"
        .to_vec();
    let expected = "\
        CODE RC ERRORTEXT ADDITIONAL MESSAGE DESCRIPTION STACKFRAMES TRACEBACK POSITION PROGRAM PACKAGE CONDITION PROPAGATED THROWN INSTRUCTION\n\
        7 *-*                 return 1 / 0\n\
        7 *-*               call failing arg(1) - 1;\n\
        7 *-*         call failing arg(1) - 1;\n\
        5 *-*   call failing 2\n\
        1 *-* call syntaxes\n\
        INTERNALCALL 7 39\n\
        INTERNALCALL 7 49\n\
        INTERNALCALL 7 43\n\
        INTERNALCALL 5 27\n\
        PROGRAM 1 24\n\
        5 6 mine 7 *-*                 return 1 / 0\n\
        5 0 front\n\
        16 one more other 1 7\n\
        CONDITION DESCRIPTION PROPAGATED THROWN ADDITIONAL RESULT STACKFRAMES TRACEBACK POSITION PROGRAM PACKAGE INSTRUCTION\n\
        13 *-* raise user long_condition_name description 'why' additional 5 return 7\n\
        9 *-*   call raising\n\
        2 *-* call users\n\
        ROUTINE 13 81\n\
        INTERNALCALL 9 25\n\
        PROGRAM 2 21\n\
        3 4 mine 13 *-* raise user long_condition_name description 'why' additional 5 return 7\n\
        3 0 front\n\
        13 one more other 0 13\n\
        3\n";
    let name = "/tmp/condition_order.rex";
    let plain = crate::run_program(name, text.clone(), crate::Invocation::none());
    let stderr = String::from_utf8_lossy(&plain.stderr);
    assert_eq!(plain.exit_code, 0, "{stderr}");
    assert_eq!(String::from_utf8_lossy(&plain.stdout), expected);
    let swept = crate::run_program_collect_every_alloc(name, text, crate::Invocation::none());
    assert_eq!(
        String::from_utf8_lossy(&swept.stdout),
        expected,
        "under a collection at every allocation"
    );
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// **A `CALL ON` handler's condition object is a root for as long as the
/// handler runs**, a routine it calls included, once the trap queue has
/// handed it to the handler's activation. The stdout is the oracle's; the
/// output before the nested call is what gives a collection somewhere to
/// fall between the handover and the read.
#[test]
fn a_call_on_handlers_condition_object_survives_a_collection_at_every_allocation() {
    let text = b"call on error name onerror\n\
        \"sh -c 'exit 3'\"\n\
        exit\n\
        onerror:\n\
        say 'a command condition'\n\
        call report\n\
        return\n\
        report:\n\
        o = condition('O')\n\
        say o~class~id\n\
        return\n"
        .to_vec();
    let name = "/tmp/handler_condition.rex";
    let plain = crate::run_program(name, text.clone(), crate::Invocation::none());
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "a command condition\nDirectory\n"
    );
    let swept = crate::run_program_collect_every_alloc(name, text, crate::Invocation::none());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// A fresh loop condition remains readable after its trace line allocates.
#[test]
fn a_traced_loop_condition_keeps_its_fresh_concatenation() {
    let text = b"signal on syntax\ntrace r\ndo while ('badvalue' || 'badvalue')\n  nop\nend\nexit\nsyntax:\ntrace off\nsay condition('O')~code condition('O')~additional[1]\n".to_vec();
    let plain = crate::run_program(
        "/tmp/rooted-loop.rex",
        text.clone(),
        crate::Invocation::none(),
    );
    assert_eq!(plain.exit_code, 0);
    assert_eq!(plain.stdout, b"34.3 badvaluebadvalue\n");
    let stressed = crate::run_program_collect_every_alloc(
        "/tmp/rooted-loop.rex",
        text,
        crate::Invocation::none(),
    );
    assert!(stressed.collections > 0);
    assert_eq!(stressed.stdout, plain.stdout);
    assert_eq!(stressed.stderr, plain.stderr);
    assert_eq!(stressed.exit_code, plain.exit_code);
}

/// The two-element control can retain its next element as the current receiver.
#[test]
fn a_truth_conversion_keeps_the_fresh_array_answer() {
    truth_array_conversion(2);
}

/// A later element remains live after an earlier return replaces the exit-value root.
#[test]
fn a_truth_conversion_keeps_the_third_fresh_array_element() {
    truth_array_conversion(3);
}

fn truth_array_conversion(parts: usize) {
    // Each OBJECTNAME return replaces the global exit-value root. Three elements
    // leave one future receiver across the second element's allocation.
    let elements = vec![".part~new"; parts].join(", ");
    let text = format!("signal on syntax\na = .array~of(.comp~new)\nsay a~hasItem(.comp~new)\nexit\nsyntax:\nsay condition('O')~code condition('O')~additional[1]\n::class comp\n::method '=='\nreturn .array~of({elements})\n::class part\n::method objectName\nx = copies('x', 100)\nreturn 'A'\n").into_bytes();
    let plain = crate::run_program(
        "/tmp/rooted-truth.rex",
        text.clone(),
        crate::Invocation::none(),
    );
    assert_eq!(plain.exit_code, 0);
    assert_eq!(
        plain.stdout,
        format!("34.901 {}\n", vec!["A"; parts].join("\n")).as_bytes()
    );
    let stressed = crate::run_program_collect_every_alloc(
        "/tmp/rooted-truth.rex",
        text,
        crate::Invocation::none(),
    );
    assert!(stressed.collections > 0);
    assert_eq!(stressed.stdout, plain.stdout);
    assert_eq!(stressed.stderr, plain.stderr);
    assert_eq!(stressed.exit_code, plain.exit_code);
}

/// The condition objects of nested messages that one error ended share the
/// frame of a level the error had left, and nothing else that a program can
/// change but what the raise supplied: a change to one shows in no other, and
/// `result` raises a condition made from the changed one. It is the same where
/// the frames the messages share were collected between two settlements.
// spec: class.message.errorcondition.fixed
#[test]
fn the_condition_objects_of_nested_messages_share_only_left_frames() {
    let text = br#".local~messages = .array~new
do
  .t~new~run(3)
catch raised = syntax
  nop
end
m = .messages
/* Which of the objects that two messages' conditions name are one object. */
do i = 1 to m~items - 1
  a = m[i]~errorCondition
  b = m[i + 1]~errorCondition
  say (a == b) (a == raised) (a~additional == b~additional) (a~stackFrames == b~stackFrames) (a~traceback == b~traceback)
  same = ''
  at = 0
  shared = ''
  context = ''
  text = ''
  do f over a~stackFrames~makeArray; at = at + 1
    g = b~stackFrames~makeArray[at]
    same = same || (f == g)
    shared = shared || (f~arguments == g~arguments)
    context = context || (f~context == g~context)
    text = text || (f~traceLine~identityHash == g~traceLine~identityHash)
  end
  say same shared context text
end
c = m[2]~errorCondition
c~traceback~append('added')
c~stackFrames~firstItem~arguments[1] = 'changed'
do f over c~stackFrames
  f~arguments[2] = 'changed'
end
c~put('put', 'X')
do e over m
  c = e~errorCondition
  line = c~traceback~items c~hasIndex('X')
  do f over c~stackFrames
    line = line f~arguments~items':'f~arguments~toString('l', ',')
  end
  say line
end
do e over m
  do
    e~result
  catch c = syntax
    say c~traceback~items c~hasIndex('X') c~stackFrames~items
  end
end
exit
::class t
::method run
  use arg n
  if n = 0 then raise syntax 93.900 array ('failed')
  m = .message~new(self, 'run', 'I', n - 1)
  .messages~append(m)
  interpret 'm~send'
"#
    .to_vec();
    let name = "/tmp/nested_message_conditions.rex";
    let plain = crate::run_program(name, text.clone(), crate::Invocation::none());
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "0 0 1 0 0\n\
         11111100000 11111100000 11111111011 11111100000\n\
         0 0 1 0 0\n\
         11100000000 11100000000 11111011011 11100000000\n\
         11 0 2:changed,changed 1:changed 1:changed 2:1,changed 1:changed 1:changed 1:2 0: 0: 1:3 0:\n\
         12 1 2:changed,changed 1:changed 1:changed 2:1,changed 1:changed 1:changed 2:2,changed 1:changed 1:changed 2:3,changed 1:changed\n\
         11 0 2:changed,changed 1:changed 1:changed 1:1 0: 0: 1:2 0: 0: 1:3 0:\n\
         11 0 11\n\
         12 1 11\n\
         11 0 11\n",
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    let swept = crate::run_program_collect_every_alloc(name, text, crate::Invocation::none());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert!(swept.collections > 0, "the stress mode did not collect");
}
