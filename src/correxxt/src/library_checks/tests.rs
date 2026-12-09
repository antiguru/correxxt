//! Deviation 206 (r[class.object.deviation.206]): the instance methods of the
//! library's Rexx-written classes that use their object's state refuse a
//! scope other than their class's own, and the rest run wherever they are
//! given.

use std::collections::{BTreeMap, BTreeSet};

use correxxt_parse::{AttributeStyle, DirectiveKind, InstructionKind, Program, VariableRef};

use super::uses_object_state;
use crate::Interp;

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
    /// attributes: what a borrowed method that reads the wrong scope's
    /// variables answers in ooRexx.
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

/// Whether directive `index` uses its object's state, read from its source
/// alone, apart from [`uses_object_state`]: an instance attribute or
/// `DELEGATE` does, as does a body with an `EXPOSE`; a class method or an
/// abstract one does not. `None` for an `EXTERNAL` one, which the native
/// entry point decides.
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
/// copied by `inheritInstanceMethods`, and a stateless method borrowed. The
/// same method given to the subclass's instance by `setMethod` refuses.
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
         signal on syntax\n\
         say f~n\n\
         exit\n\
         syntax: say 'SYNTAX' condition('o')~code condition('o')~message\n\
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
        lines[..lines.len() - 1],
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
        ],
        "{output}"
    );
    let last = lines.last().copied().unwrap_or_default();
    assert!(last.starts_with("SYNTAX 98.907 "), "{output}");
    assert!(last.contains("File"), "the error names the class: {last}");
}

/// A method that uses no state answers where it is borrowed, as in ooRexx:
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

/// Every library directive the rule checks lies in the file of the class it
/// is charged to, after that class's `::CLASS` and before the next one, so a
/// directive the next file starts with, a floating `::METHOD` included, is
/// never charged to the class before it; every class whose methods are
/// checked resolves to its class object; and each class the issue named has
/// checked methods.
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
    for name in [
        "FILE",
        "CIRCULARQUEUE",
        "REXXQUEUE",
        "STREAMSUPPLIER",
        "ALARM",
        "STREAM",
        "TICKER",
        "MONITOR",
        "COLUMNCOMPARATOR",
        "CASELESSCOLUMNCOMPARATOR",
        "INVERTINGCOMPARATOR",
        "NUMERICCOMPARATOR",
        "COMMANDCONTEXT",
        "COMMANDINPUT",
        "COMMANDOUTPUT",
        "NATIVECOMMANDHANDLER",
        "SINGLETON",
        "DATETIME",
        "TIMESPAN",
    ] {
        assert!(charged.contains(name), "{name} has no checked method");
    }
}
