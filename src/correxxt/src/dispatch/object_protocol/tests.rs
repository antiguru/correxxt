//! Messages in cases that a program meets seldom. Each runs with a collection at every allocation
//! too, since a message object alone can hold what its send works on.

use crate::{Invocation, run_program, run_program_collect_every_alloc};

/// What `source` writes, which is the same whether the collector runs or not. It can call
/// `code(expression)`, a routine that answers the value or the code of the error.
fn output_of(source: &str) -> String {
    let text = || {
        let code = "\
::routine code
  signal on syntax
  parse arg expression
  interpret 'value =' expression
  return value
syntax: return condition('o')~code
";
        format!("{source}{code}").into_bytes()
    };
    let plain = run_program("/t.rex", text(), Invocation::none());
    let stderr = String::from_utf8_lossy(&plain.stderr);
    assert_eq!(plain.exit_code, 0, "{stderr}");
    let swept = run_program_collect_every_alloc("/t.rex", text(), Invocation::none());
    assert!(swept.collections > 0, "the stress mode did not collect");
    let stdout = String::from_utf8_lossy(&plain.stdout).into_owned();
    assert_eq!(String::from_utf8_lossy(&swept.stdout), stdout);
    assert_eq!(swept.exit_code, 0);
    stdout
}

/// The array conversion that `sendWith` asks for gives the message that runs `sendWith` another
/// target, and nothing else holds the first one. `sendWith` goes on with it.
#[test]
fn a_send_keeps_what_it_works_on_when_its_message_changes() {
    let out = output_of(
        "\
m = .message~new(.t~new('the first' || ' target'), 'sendWith', 'I', 'who', .asked~new)
.local~m = m
say m~send
say m~target m~arguments[1]
::class asked
::method makeArray
  call code '.m~send(\"another\" || \" target\", \"another\" || \" argument\")'
  return .array~of('an' || ' argument')
::class t
::method init
  expose name
  use arg name
::method who
  expose name
  return name 'got' arg(1)
",
    );
    assert_eq!(
        out,
        "the first target got an argument\nanother target another argument\n"
    );
}

/// The methods of `Message` on an object of another class (`class.object.borrowed-native`).
#[test]
fn an_object_that_holds_no_message_is_refused() {
    let out = output_of(
        "\
do name over .array~of('send', 'sendWith', 'start', 'startWith', 'reply', 'replyWith', -
    'messageComplete', 'triggered')
  .local~o = .plain~new(name)
  if name~right(4) = 'With' then say name code('.o~'name'(1, .array~of(2))')
  else say name code('.o~'name'(1)')
end
::class plain
::method init
  use arg name
  self~setMethod(name, .message~method(name))
",
    );
    let refused = |name: &str| format!("{name} 98.907\n");
    let names = [
        "send",
        "sendWith",
        "start",
        "startWith",
        "reply",
        "replyWith",
        "messageComplete",
        "triggered",
    ];
    assert_eq!(out, names.map(refused).concat());
}

/// `class.object.send`: which arrays name a message, and what an instance of a subclass of Array
/// does.
#[test]
fn an_array_that_names_a_message_has_a_name_and_a_class() {
    let out = output_of(
        "\
.local~o = .t~new
say code('.o~send(.array~new(5)~~put(\"who\", 1)~~put(.t, 2))')
say code('.o~send(.array~new(1, 2)~~put(\"who\", 1, 1)~~put(.t, 1, 2))')
say code('.o~send(.array~new(2)~~put(\"who\", 1))')
say code('.o~send(.itself~of(\"who\", .t))')
say code('.o~send(.itself~of(\"who\"))')
say code('.o~send(.none~of(\"who\", .t))')
say code('.o~send(.array~of(.named~new, .t))')
::class t
::method who
  return 'who'
::class itself subclass array
::method request
  return self
::class none subclass array
::method request
  say 'request' arg(1)
  return .nil
::method makeString
  say 'not sent'
  return 'who'
::class named
::method makeString
  return 'w' || 'ho'
",
    );
    assert_eq!(
        out,
        "who\n93.946\n93.946\nwho\n93.946\nrequest ARRAY\n93.972\nwho\n"
    );
}

/// `run` and `request` are levels of their own while they run a method or ask an object.
#[test]
fn run_and_request_have_a_stack_frame() {
    let out = output_of(
        "\
o = .t~new
o~go(.array~of('call levels .context', 'return'))
o~go(.asked~new)
o~go('return', 'A', .asked~new)
call levels .context
x = .asked~new~request('ARRAY')
::class t
::method go
  if arg() = 1 then self~run(arg(1))
  else self~run(arg(1), arg(2), arg(3))
::class asked
::method makeArray
  call levels .context
  return .array~of('return')
::routine levels
  names = ''
  do frame over arg(1)~stackFrames
    names = names frame~type':'frame~name
  end
  say names~strip
",
    );
    assert_eq!(
        out,
        "\
ROUTINE:LEVELS METHOD:*UNNAMED* METHOD:RUN METHOD:GO PROGRAM:/t.rex
ROUTINE:LEVELS METHOD:MAKEARRAY METHOD:REQUEST METHOD:RUN METHOD:GO PROGRAM:/t.rex
ROUTINE:LEVELS METHOD:MAKEARRAY METHOD:REQUEST METHOD:RUN METHOD:GO PROGRAM:/t.rex
ROUTINE:LEVELS PROGRAM:/t.rex
ROUTINE:LEVELS METHOD:MAKEARRAY METHOD:REQUEST PROGRAM:/t.rex
"
    );
}

/// `halt` answers 0 for a message that did not run because its start was refused, and an array that
/// is missing is refused before the message is asked whether it was started
/// (`class.message.halt`, `class.message.sendwith`).
#[test]
fn a_refused_start_leaves_nothing_to_halt() {
    let source = "\
m = .message~new('abc', .array~of('who', .t))
call try m, 'start'
say m~halt
m = .message~new(.t~new, 'who')
m~start; m~wait
say m~halt
call try m, 'sendWith(, .nil)'
exit
try: signal on syntax; use arg o, e; interpret 'o~'e; return
syntax: say e condition('o')~code; return
::class t
::method who; return 1
";
    assert_eq!(
        output_of(source),
        "start 93.957\n0\n1\nsendWith(, .nil) 88.913\n"
    );
}
