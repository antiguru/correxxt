//! Deviation 206 (r[class.object.deviation.206]): the instance methods of the
//! library's Rexx-written classes that use their object's state refuse a
//! scope other than their class's own, and the rest run wherever they are
//! given.

use std::collections::{BTreeMap, BTreeSet};

use correxxt_parse::{AttributeStyle, DirectiveKind, InstructionKind, Program, VariableRef};

use super::uses_object_state;
use crate::Interp;
use crate::dispatch::native::{self, Receiver};

/// The library program, parsed apart from any interpreter.
fn library() -> Program {
    correxxt_parse::parse_program(correxxt_lib::LIBRARY.source.to_vec())
        .expect("the library parses")
}

/// One `::CLASS` of the library and what its directives define.
struct ClassShape {
    /// Upper-case instance method name to the directive defining it.
    methods: BTreeMap<String, usize>,
    /// The upper-case names of the variables its methods expose and of its
    /// attributes: what a borrowed method that read the variables of the
    /// scope it runs in, and not its object's state, would answer where an
    /// unset variable reads as its name.
    variables: BTreeSet<String>,
}

/// Every `::CLASS` of the library by name, with the directives that follow it
/// in its own source file.
fn class_shapes(program: &Program) -> BTreeMap<String, ClassShape> {
    let file_of = |index: usize| correxxt_lib::file_at(program.directives[index].clause_span.start);
    let upper = |name: &[u8]| String::from_utf8_lossy(name).to_ascii_uppercase();
    let mut shapes = BTreeMap::new();
    for (start, directive) in program.directives.iter().enumerate() {
        let DirectiveKind::Class(class) = &directive.kind else {
            continue;
        };
        let file = file_of(start);
        let mut shape = ClassShape {
            methods: BTreeMap::new(),
            variables: BTreeSet::new(),
        };
        for index in start + 1..program.directives.len() {
            if file_of(index) != file {
                break;
            }
            let mut names = Vec::new();
            let mut body = None;
            match &program.directives[index].kind {
                DirectiveKind::Class(_) => break,
                DirectiveKind::Method(method) if !method.class_method => {
                    let name = upper(&method.name);
                    if method.attribute {
                        shape.variables.insert(name.clone());
                        names.push(format!("{name}="));
                    }
                    names.push(name);
                    body = method.body.as_deref();
                }
                DirectiveKind::Attribute(attribute) if !attribute.class_method => {
                    let name = upper(&attribute.name);
                    if attribute.body.is_none() {
                        shape.variables.insert(name.clone());
                    }
                    match attribute.style {
                        AttributeStyle::Both => names.extend([name.clone(), format!("{name}=")]),
                        AttributeStyle::Get => names.push(name),
                        AttributeStyle::Set => names.push(format!("{name}=")),
                    }
                    body = attribute.body.as_deref();
                }
                DirectiveKind::Constant(constant) => names.push(upper(&constant.name)),
                _ => {}
            }
            for instruction in body.iter().flat_map(|body| body.instructions.iter()) {
                if let InstructionKind::Expose { variables } = &instruction.kind {
                    for variable in variables {
                        let (VariableRef::Direct(id) | VariableRef::Indirect(id)) = variable;
                        shape
                            .variables
                            .insert(program.symbols.name(*id).to_ascii_uppercase());
                    }
                }
            }
            for name in names {
                shape.methods.insert(name, index);
            }
        }
        shapes.insert(upper(&class.name), shape);
    }
    shapes
}

/// Runs `source` and answers its standard output; the run must end cleanly.
fn run(source: &str) -> String {
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr).into_owned();
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

/// Borrows every instance method of every Rexx-written library class onto an
/// object of a plain class, private ones included, and sends it with no
/// arguments from inside that object. A method that uses its object's state
/// raises `SYNTAX 98.907`, whose message names the class; none raises
/// `SYNTAX 98.901` for the object it was given to, the error of an instance
/// whose `init` never ran, and none answers the name of one of its class's
/// variables, as one reading the wrong scope's variables would. (A private
/// method that reads a stream it is given raises `SYNTAX 98.901` for the
/// missing argument, which is not the receiver.)
#[test]
fn every_borrowed_library_method_refuses_or_reads_no_state() {
    let program = library();
    let shapes = class_shapes(&program);
    assert!(shapes.len() > 40, "the library's classes were not found");
    let mut source = String::new();
    for name in shapes.keys() {
        source.push_str(&format!("call borrow '{name}'\n"));
    }
    source.push_str(
        "exit\n\
         borrow: procedure\n\
         \x20 cls = .file~package~findClass(arg(1))\n\
         \x20 if cls == .nil then do\n\
         \x20   say '@@' arg(1) '(none)'\n\
         \x20   return\n\
         \x20 end\n\
         \x20 s = cls~methods(cls)\n\
         \x20 do while s~available\n\
         \x20   name = s~index\n\
         \x20   m = s~item\n\
         \x20   s~next\n\
         \x20   r = .plain~new~go(m)\n\
         \x20   say '@@' arg(1) name r~changeStr('0a'x, ' ')\n\
         \x20 end\n\
         \x20 return\n\
         ::class plain\n\
         ::method go\n\
         \x20 self~setMethod('X', arg(1))\n\
         \x20 signal on syntax\n\
         \x20 signal on notready\n\
         \x20 self~x\n\
         \x20 if \\var('RESULT') then return 'ok'\n\
         \x20 if result~isA(.string) then return 'ok' result\n\
         \x20 return 'ok' result~class~id\n\
         syntax: return 'SYNTAX' condition('o')~code'|'condition('o')~message\n\
         notready: return 'NOTREADY'\n",
    );
    let output = run(&source);
    let mut answered: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for line in output.lines() {
        let Some(rest) = line.strip_prefix("@@ ") else {
            continue;
        };
        let mut words = rest.splitn(3, ' ');
        let class = words.next().unwrap_or_default().to_owned();
        let method = words.next().unwrap_or_default().to_owned();
        let outcome = words.next().unwrap_or_default().to_owned();
        assert_ne!(method, "(none)", "{class} is not in the library package");
        answered.entry(class).or_default().insert(method, outcome);
    }
    let mut checked = 0;
    for (class, shape) in &shapes {
        let got = answered.get(class).cloned().unwrap_or_default();
        assert_eq!(
            got.keys().collect::<Vec<_>>(),
            shape.methods.keys().collect::<Vec<_>>(),
            "the instance methods of {class}"
        );
        for (method, answer) in &got {
            let directive = shape.methods[method];
            let (outcome, message) = answer.split_once('|').unwrap_or((answer, ""));
            assert!(
                !(outcome == "SYNTAX 98.901" && message.contains("PLAIN")),
                "{class}~{method}: {message}"
            );
            if outcome == "SYNTAX 98.907" {
                assert!(
                    message.to_ascii_uppercase().contains(class.as_str()),
                    "{class}~{method}: {message}"
                );
            }
            if let Some(answer) = outcome.strip_prefix("ok ") {
                assert!(
                    !shape
                        .variables
                        .contains(&answer.trim().to_ascii_uppercase()),
                    "{class}~{method} answered the name of a variable: {answer}"
                );
            }
            let uses = match written_state(&program, directive) {
                Some(uses) => {
                    assert_eq!(
                        uses_object_state(&program, directive),
                        uses,
                        "{class}~{method} is classified otherwise than its source reads"
                    );
                    uses
                }
                None => uses_object_state(&program, directive),
            };
            if uses {
                checked += 1;
                assert_eq!(outcome, "SYNTAX 98.907", "{class}~{method} uses state");
            } else {
                assert_ne!(outcome, "SYNTAX 98.907", "{class}~{method} uses no state");
            }
        }
    }
    assert!(checked > 150, "only {checked} methods were checked");
    // Native entry points read as their Rust bodies use the receiver: these
    // read only their arguments, and these read the receiver's state.
    for (class, method) in [
        ("FILE", "ISDIRECTORYIMPL"),
        ("FILE", "LISTIMPL"),
        ("REXXQUEUE", "CORREXXT_QUEUE_NAME"),
        ("TICKER", "!STOPTIMER"),
        ("COMMANDINPUT", "!COUNTVALUE"),
    ] {
        let outcome = &answered[class][method];
        assert!(
            !outcome.starts_with("SYNTAX 98.907"),
            "{class}~{method}: {outcome}"
        );
    }
    for (class, method) in [
        ("STREAM", "QUALIFY"),
        ("REXXQUEUE", "QUEUED"),
        ("COMMANDCONTEXT", "ISVALID"),
        ("ALARM", "!STARTTIMER"),
    ] {
        let outcome = &answered[class][method];
        assert!(
            outcome.starts_with("SYNTAX 98.907|"),
            "{class}~{method}: {outcome}"
        );
    }
}

/// The entry points whose flag no two receivers in a program show, each with
/// the flag it holds and why.
const PINNED_RECEIVERS: &[(&str, Receiver, &str)] = &[
    (
        "alarm_startTimer",
        Receiver::Read,
        "sets the Alarm variables EVENTSEMHANDLE and TIMERSTARTED of its receiver, then waits",
    ),
    (
        "ticker_createTimer",
        Receiver::Read,
        "sets the Ticker variable EVENTSEMHANDLE of its receiver, which only Ticker's methods see",
    ),
    (
        "ticker_waitTimer",
        Receiver::Read,
        "reads the Ticker variable CANCELED of its receiver once the timer is posted, else waits",
    ),
    (
        "alarm_stopTimer",
        Receiver::Unread,
        "posts the timer its argument names and reads the waiters' CANCELED, not its receiver's",
    ),
    (
        "ticker_stopTimer",
        Receiver::Unread,
        "posts the timer its argument names and reads the waiters' CANCELED, not its receiver's",
    ),
];

/// The entry points bound only to class methods, which the rule never checks
/// whatever the flag says; each body reads its arguments and the
/// interpreter's tables, not the class object it is sent to.
const CLASS_ONLY_RECEIVERS: &[&str] = &[
    "cmdhandler_environments",
    "cmdhandler_handler",
    "cmdhandler_handlers",
    "cmdhandler_register",
    "cmdhandler_deregister",
    "correxxt_file_line_end",
    "file_case_sensitive",
    "file_list_roots",
    "file_search_path_impl",
    "file_temporary_path",
    "rexx_create_queue",
    "rexx_delete_queue",
    "rexx_queue_exists",
    "rexx_open_queue",
];

/// Every entry point of the `REXX` package that a library method is bound to
/// carries the `Receiver` flag that running it shows. `receivers.rex` sends
/// each entry the same statement on two receivers of its class whose state
/// differs, one of them often an object whose `init` never ran: an entry
/// flagged `Read` answers differently for the two, and one flagged `Unread`
/// answers the same, with no error. The entries no program can show that way
/// are pinned with their reason, and those bound only to class methods are
/// listed, each checked to be so bound.
#[test]
fn each_native_receiver_flag_is_what_running_it_shows() {
    let program = library();
    let mut bound: BTreeMap<String, Vec<bool>> = BTreeMap::new();
    for directive in &program.directives {
        let DirectiveKind::Method(method) = &directive.kind else {
            continue;
        };
        if let Some(native::MethodExternal::LibraryRexx(Ok(entry))) =
            native::method_external(method)
        {
            bound
                .entry(entry.name.to_owned())
                .or_default()
                .push(method.class_method);
        }
    }
    let dir = std::env::temp_dir().join(format!("correxxt-receivers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory is made");
    let source = include_str!("receivers.rex")
        .replace("@DIR@", dir.to_str().expect("the directory's name is text"));
    let output = run(&source);
    let _ = std::fs::remove_dir_all(&dir);
    let mut shown: BTreeMap<String, (String, String)> = BTreeMap::new();
    for line in output.lines() {
        let Some(rest) = line.strip_prefix("@@ ") else {
            continue;
        };
        let parts: Vec<&str> = rest.split(" | ").collect();
        let [entry, a, b] = parts[..] else {
            panic!("{line}");
        };
        let earlier = shown.insert(entry.to_owned(), (a.to_owned(), b.to_owned()));
        assert!(earlier.is_none(), "{entry} is shown twice");
    }
    let mut seen = BTreeSet::new();
    for entry_point in native::entry_points() {
        let name = entry_point.entry;
        seen.insert(name);
        let entry = native::entry_point(name.as_bytes()).expect("the table exports it");
        let bindings = bound.get(name).cloned().unwrap_or_default();
        assert!(!bindings.is_empty(), "no library method is bound to {name}");
        if CLASS_ONLY_RECEIVERS.contains(&name) {
            assert!(
                bindings.iter().all(|class_method| *class_method),
                "{name} is bound to an instance method"
            );
            assert!(!shown.contains_key(name), "{name} is both listed and shown");
            continue;
        }
        if let Some((_, flag, reason)) = PINNED_RECEIVERS.iter().find(|(n, ..)| *n == name) {
            assert_eq!(entry.receiver, *flag, "{name}: {reason}");
            assert!(!shown.contains_key(name), "{name} is both pinned and shown");
            continue;
        }
        let (a, b) = shown
            .get(name)
            .unwrap_or_else(|| panic!("{name} has no evidence in receivers.rex: {output}"));
        match entry.receiver {
            Receiver::Read => assert_ne!(a, b, "{name} is flagged Read"),
            Receiver::Unread => {
                assert_eq!(a, b, "{name} is flagged Unread");
                assert!(a.starts_with("ok "), "{name}: {a}");
            }
        }
    }
    for name in shown.keys() {
        assert!(seen.contains(name.as_str()), "{name} is not an entry point");
    }
    for name in CLASS_ONLY_RECEIVERS
        .iter()
        .chain(PINNED_RECEIVERS.iter().map(|(name, ..)| name))
    {
        assert!(seen.contains(name), "{name} is not an entry point");
    }
}

/// Whether directive `index` uses its object's state, read from its source:
/// an instance attribute or `DELEGATE` does, as does a body with an
/// `EXPOSE`; a class method or an abstract one does not. `None` for an
/// `EXTERNAL` one, which the native entry point decides.
///
/// This restates the rules of [`uses_object_state`] for Rexx-written
/// methods one for one, so it is no independent check of them: it catches a
/// change to one of the two that the other does not follow. What checks the
/// classification against behaviour is the runtime: the borrowed sends in
/// the test above, which must refuse where a method is stateful and must not
/// answer a variable's name where it is not, and, for the native entry
/// points, the flags that `receivers.rex` ties to what running each entry
/// shows.
fn written_state(program: &Program, index: usize) -> Option<bool> {
    let exposes = |body: Option<&correxxt_parse::CodeBody>| {
        body.is_some_and(|body| {
            body.instructions
                .iter()
                .any(|instruction| matches!(instruction.kind, InstructionKind::Expose { .. }))
        })
    };
    match &program.directives[index].kind {
        DirectiveKind::Method(method) => Some(if method.class_method || method.abstract_ {
            false
        } else if method.attribute || method.delegate.is_some() {
            true
        } else if method.external.is_some() {
            return None;
        } else {
            exposes(method.body.as_deref())
        }),
        DirectiveKind::Attribute(attribute) => {
            Some(if attribute.class_method || attribute.abstract_ {
                false
            } else if attribute.external.is_some() {
                return None;
            } else {
                attribute.delegate.is_some()
                    || attribute.body.is_none()
                    || exposes(attribute.body.as_deref())
            })
        }
        _ => Some(false),
    }
}

/// The ways a library method legitimately runs in its class's scope keep
/// working: an instance of a subclass, a `Message` whose scope is the class,
/// a class inheriting the mixins, a `Singleton` class, the collection mixins
/// copied by `share_library_methods`, and a stateless method borrowed. The
/// same method given to the subclass's instance by `setMethod` answers too.
#[test]
fn the_class_scope_routes_keep_working() {
    let output = run("f = .fsub~new('/tmp')\n\
         say f~name f~isDirectory f~absolutePath\n\
         say .message~new(f, ('NAME', .file))~send\n\
         a = .k~new(1); b = .k~new(2)\n\
         say (a < b) (a > b) (a = b) a~compareTo(b)\n\
         say (.sg~new == .sg~new)\n\
         say .array~of(1, 2, 3)~supplier~allItems~items\n\
         say .set~of(1, 2)~union(.set~of(3))~items .bag~of(1, 1)~intersection(.bag~of(1))~items\n\
         r = .relation~new; r[1] = 'a'; say r~union(.relation~new)~items\n\
         c = .circularQueue~new(2); c~queue(1); c~queue(2); c~queue(3)\n\
         say c~size c~makeArray~toString(, ',')\n\
         say .array~of('ba', 'ab')~sortWith(.columnComparator~new(2, 1))~toString(, ',')\n\
         say .array~of(1, 3, 2)~sortWith(.isub~new(.numericComparator~new))~toString(, ',')\n\
         say .timespan~fromMinutes(61)~hours .datetime~new(2020, 1, 2)~isoDate\n\
         f~sm('N', .file~method('NAME'))\n\
         say f~n\n\
         ::class fsub subclass file\n\
         ::method sm\n\
         \x20 self~setMethod(arg(1), arg(2))\n\
         ::class isub subclass invertingComparator\n\
         ::class k inherit Comparable Orderable\n\
         ::method init\n\
         \x20 expose v\n\
         \x20 use arg v\n\
         ::method v\n\
         \x20 expose v\n\
         \x20 return v\n\
         ::method compareTo\n\
         \x20 expose v\n\
         \x20 return v - arg(1)~v\n\
         ::class sg metaclass Singleton\n");
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(
        lines,
        [
            "tmp 1 /tmp",
            "tmp",
            "1 0 0 -1",
            "1",
            "3",
            "3 1",
            "1",
            "2 2,3",
            "ba,ab",
            "3,2,1",
            "1 2020-01-02T00:00:00.000000",
            "tmp",
        ],
        "{output}"
    );
}

/// A method that uses no state answers where it is borrowed, as
/// r[class.object.library-scope] says:
/// `compareTo` of `Comparable` given to a plain object compares it with
/// itself, and the stateless `makeString` of `TimeSpan` sends `string` to
/// its receiver. A stateful one beside them refuses.
#[test]
fn a_stateless_borrowed_method_answers() {
    let output = run(
        "o = .object~enhanced(.directory~of(('X', .comparable~method('COMPARETO'))))\n\
         say o~x(o)\n\
         t = .plain~new\n\
         t~sm('M', .timespan~method('MAKESTRING'))\n\
         t~sm('C', .columnComparator~method('COMPARE'))\n\
         say t~m\n\
         signal on syntax\n\
         say t~c('ab', 'ac')\n\
         exit\n\
         syntax: say 'SYNTAX' condition('o')~code\n\
         ::class plain\n\
         ::method sm\n\
         \x20 self~setMethod(arg(1), arg(2))\n\
         ::method string\n\
         \x20 return 'plain'\n",
    );
    assert_eq!(output, "0\nplain\nSYNTAX 98.907\n");
}

/// A stateful library method borrowed onto an instance of its class or of a
/// subclass runs in its class's scope and reads the object's state there, by
/// every route that borrows it: `setMethod` with `FLOAT` and with `OBJECT`,
/// `run`, `define` on the subclass and `enhanced` on the class and on the
/// subclass, for a Rexx body, a generated accessor and an `EXTERNAL` method
/// alike. The same methods given to a plain object still refuse.
#[test]
fn a_method_borrowed_onto_its_class_runs_in_its_scope() {
    let output = run("f = .fsub~new('/tmp')\n\
         f~sm('N', .file~method('NAME'), 'FLOAT')\n\
         f~sm('D', .file~method('ISDIRECTORY'), 'OBJECT')\n\
         f~sm('P', .file~method('PATH'), 'FLOAT')\n\
         say f~n f~d f~p f~runIt(.file~method('PARENT'))\n\
         .fsub~define('DN', .file~method('NAME'))\n\
         say f~dn .fsub~new('/var/log')~dn\n\
         e = .fsub~enhanced(.directory~of(('E', .file~method('NAME'))), '/etc')\n\
         g = .file~enhanced(.directory~of(('E', .file~method('NAME'))), '/usr')\n\
         say e~e g~e\n\
         s = .ssub~new('/tmp/abc')\n\
         s~sm('Q', .stream~method('QUALIFY'))\n\
         say s~q\n\
         call try 'NAME'\n\
         call try 'PATH'\n\
         call try 'QUALIFY', .stream\n\
         exit\n\
         try: procedure\n\
         \x20 use arg name, class = (.file)\n\
         \x20 o = .object~enhanced(.directory~of(('X', class~method(name))))\n\
         \x20 signal on syntax\n\
         \x20 say o~x\n\
         \x20 return\n\
         syntax: say name condition('o')~code\n\
         \x20 return\n\
         ::class fsub subclass file\n\
         ::method sm\n\
         \x20 self~setMethod(arg(1), arg(2), arg(3))\n\
         ::method runIt\n\
         \x20 return self~run(arg(1))\n\
         ::class ssub subclass stream\n\
         ::method sm\n\
         \x20 self~setMethod(arg(1), arg(2))\n");
    assert_eq!(
        output,
        "tmp 1 /tmp /\n\
         tmp log\n\
         etc usr\n\
         /tmp/abc\n\
         NAME 98.907\n\
         PATH 98.907\n\
         QUALIFY 98.907\n"
    );
}

/// A borrowed method that runs in its class's scope sees `SUPER` behind the
/// class, as a method the object inherits does: `CircularQueue`'s `queue`,
/// given to an instance of a subclass that has its own `queue`, passes to
/// `Queue`'s without running the subclass's, and its `init`, which `define`
/// gave the subclass, passes to `Queue`'s rather than to its own again. The
/// subclass's own variables of the same names stay its own: the borrowed
/// `resize`, `size` and `init` read and write the queue's limit, and the
/// subclass's methods still read theirs.
#[test]
fn a_borrowed_method_sees_super_behind_its_class_and_not_the_subclass_variables() {
    let output = run("c = .csub~new(2)\n\
         c~sm('Q', .circularQueue~method('QUEUE'))\n\
         c~sm('R', .circularQueue~method('RESIZE'))\n\
         c~sm('S', .circularQueue~method('SIZE'))\n\
         do i = 1 to 3; c~q(i); end\n\
         say c~makeArray~toString(, ',')\n\
         c~r(3)\n\
         do i = 4 to 5; c~q(i); end\n\
         say c~makeArray~toString(, ',') c~s c~size\n\
         say c~limit '|' c~givenLimit\n\
         .csub~define('REINIT', .circularQueue~method('INIT'))\n\
         d = .csub~new(2)\n\
         d~reinit(4)\n\
         say d~size d~limit\n\
         ::class csub subclass circularQueue\n\
         ::method init\n\
         \x20 expose limit givenLimit\n\
         \x20 limit = 'own limit'; givenLimit = 'own given'\n\
         \x20 forward class (super)\n\
         ::method limit\n\
         \x20 expose limit\n\
         \x20 return limit\n\
         ::method givenLimit\n\
         \x20 expose givenLimit\n\
         \x20 return givenLimit\n\
         ::method queue\n\
         \x20 say 'own queue' arg(1)\n\
         \x20 forward class (super)\n\
         ::method sm\n\
         \x20 self~setMethod(arg(1), arg(2))\n");
    assert_eq!(
        output,
        "2,3\n3,4,5 3 3\nown limit | own given\n4 own limit\n"
    );
}

/// The class object of a subclass is no instance of the class, though its
/// class-side behaviour holds the class's scope for the class's own class
/// methods: a stateful method given to it refuses, rather than reading the
/// class object's variables of that scope.
#[test]
fn a_class_object_given_an_instance_method_refuses() {
    let output = run("say .csub~csm('S', .circularQueue~method('SIZE'))\n\
         say .fsub~fsm('N', .file~method('NAME'))\n\
         call try '.csub~s'\n\
         call try '.fsub~n'\n\
         exit\n\
         try:\n\
         \x20 signal on syntax\n\
         \x20 interpret 'say' arg(1)\n\
         \x20 return\n\
         syntax: say arg(1) condition('o')~code\n\
         \x20 return\n\
         ::class csub subclass circularQueue\n\
         ::method csm class\n\
         \x20 self~setMethod(arg(1), arg(2))\n\
         \x20 return 'set'\n\
         ::class fsub subclass file\n\
         ::method fsm class\n\
         \x20 self~setMethod(arg(1), arg(2))\n\
         \x20 return 'set'\n");
    assert_eq!(output, "set\nset\n.csub~s 98.907\n.fsub~n 98.907\n");
}

/// A class whose metaclass is `Singleton` is an instance of `Singleton`, so
/// `Singleton`'s `new` given to it by `setMethod` or `run` runs in the scope of
/// `Singleton` and answers the one instance the class's own `new` made.
/// Before the class has its instance, the borrowed `new` forwards its own
/// name to `Class` to make one and so raises `SYNTAX 97.1`, not 98.907.
#[test]
fn a_class_whose_metaclass_is_the_class_runs_its_borrowed_method() {
    let output = run("signal on syntax name early\n\
         say .fresh~viaSet\n\
         early: say 'early' condition('o')~code\n\
         signal off syntax\n\
         a = .sg~new\n\
         b = .sg~viaSet\n\
         say 'setMethod:' (a == b) b~class~id\n\
         c = .sg~viaRun\n\
         say 'run:' (a == c) c~class~id\n\
         exit\n\
         ::class sg metaclass Singleton\n\
         ::method viaSet class\n\
         \x20 self~setMethod('N2', .singleton~method('NEW'))\n\
         \x20 return self~n2\n\
         ::method viaRun class\n\
         \x20 return self~run(.singleton~method('NEW'))\n\
         ::class fresh metaclass Singleton\n\
         ::method viaSet class\n\
         \x20 self~setMethod('N2', .singleton~method('NEW'))\n\
         \x20 return self~n2\n");
    assert_eq!(output, "early 97.1\nsetMethod: 1 SG\nrun: 1 SG\n");
}

/// Every library directive the rule checks lies in the file of the class it
/// is charged to, after that class's `::CLASS` and before the next one, so a
/// directive the next file starts with, a floating `::METHOD` included, is
/// never charged to the class before it; every class whose methods are
/// checked resolves to its class object; and the classes with checked methods
/// are those r[class.object.deviation.206] names, the two that are not public
/// among them.
#[test]
fn each_checked_directive_belongs_to_its_own_class() {
    let mut interp = Interp::new();
    interp
        .bootstrap_library()
        .expect("the library bootstrap runs");
    let checks = interp
        .library_checks
        .as_ref()
        .expect("the library is checked");
    let program = std::rc::Rc::clone(interp.programs.get(checks.program).expect("loaded"));
    let classes: Vec<(usize, Option<&'static str>, String)> = checks
        .classes
        .iter()
        .map(|class| {
            (
                class.directive,
                class.file,
                String::from_utf8_lossy(&class.name).into_owned(),
            )
        })
        .collect();
    let mut charged: BTreeSet<String> = BTreeSet::new();
    for (index, directive) in program.directives.iter().enumerate() {
        let Some(slot) = interp.library_verdict(index) else {
            continue;
        };
        let (start, file, name) = &classes[slot];
        assert!(*start < index, "{name} is charged a directive before it");
        assert_eq!(
            correxxt_lib::file_at(directive.clause_span.start),
            *file,
            "{name} is charged a directive of another file"
        );
        assert!(
            classes
                .iter()
                .all(|(other, ..)| *other <= *start || *other > index),
            "{name} is charged a directive past the next ::CLASS"
        );
        assert!(
            interp.library_class_object(slot).is_some(),
            "{name} resolves to its class"
        );
        charged.insert(name.clone());
    }
    // The classes r[class.object.deviation.206] names, and `SupplierMixin`,
    // whose two checked methods r[class.object.library-scope] names, and only those.
    let named: BTreeSet<String> = [
        "ALARM",
        "CASELESSCOLUMNCOMPARATOR",
        "CIRCULARQUEUE",
        "COLUMNCOMPARATOR",
        "COMMANDCONTEXT",
        "COMMANDINPUT",
        "COMMANDOUTPUT",
        "DATETIME",
        "FILE",
        "INVERTINGCOMPARATOR",
        "LOCALSERVER",
        "MONITOR",
        "NATIVECOMMANDHANDLER",
        "NUMERICCOMPARATOR",
        "REXXQUEUE",
        "SINGLETON",
        "STREAM",
        "STREAMSUPPLIER",
        "SUPPLIERMIXIN",
        "TICKER",
        "TIMESPAN",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(charged, named, "the classes with checked methods");
}

#[test]
fn copies_share_the_spelling_but_resolve_the_class_independently() {
    let checks =
        super::LibraryChecks::new(crate::ProgramId::nth(0), &library(), crate::ObjRef::NIL);
    let mut copy = checks.clone();
    let original = &checks.classes[0];
    let class = &mut copy.classes[0];
    assert!(std::ptr::eq(&*original.name, &*class.name));
    class.object = Some(crate::ObjRef::heap(1, 0));
    assert!(original.object.is_none());
}
