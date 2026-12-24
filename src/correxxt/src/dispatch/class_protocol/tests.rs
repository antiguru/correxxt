use crate::{Invocation, run_program, run_program_collect_every_alloc};

/// What `program` prints, with a collection at every allocation, so that a new
/// class or method that nothing holds is gone before its next use.
fn printed(program: &str) -> String {
    let source = program.as_bytes().to_vec();
    let outcome = run_program_collect_every_alloc("/classes.rex", source, Invocation::none());
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    String::from_utf8(outcome.stdout).expect("the tests print text")
}

/// Runs each of `calls` behind `classes`, and answers the codes of the errors, `-` for none.
fn codes(classes: &str, calls: &[&str]) -> Vec<String> {
    let mut program = String::new();
    for call in calls {
        program.push_str(&format!("call try '{call}'\n"));
    }
    program.push_str(
        "exit\ntry:\n  signal on syntax name failed\n  interpret 'r =' arg(1)\n  say '-'\n  return\n\
         failed: say condition('o')~code\n  return\n",
    );
    program.push_str(classes);
    printed(&program).lines().map(str::to_owned).collect()
}

/// A metaclass that tells what it is sent and how its class stands then.
const TELLER: &str = "
::class teller subclass class
::method new class
  say 'new' arg() arg(1)
  forward class (super)
::method init
  say 'init' self~id arg() self~superclass~id self~queryMixinClass self~baseClass~id,
    self~hasMethod('ADDED') (self~package == .nil)
  forward class (super) continue
::class k
::class adder
::method supplier
  say 'supplier' arg()
  return .table~new~~put('return \"added\"', 'added')~supplier
";

#[test]
fn a_class_is_plain_at_the_first_init_and_placed_at_the_second() {
    let call = "s = .k~subclass('S', .teller, .adder~new)
say s~added s~class~id s~metaClass~id s~queryMixinClass .k~subclasses~items\n";
    assert_eq!(
        printed(&[call, TELLER].concat()),
        "new 1 S\n\
         init S 0 Object 0 S 0 0\n\
         supplier 0\n\
         init S 0 K 0 S 1 1\n\
         added TELLER TELLER 0 1\n"
    );
}

#[test]
fn a_mixin_class_becomes_one_after_the_second_init() {
    let call = "m = .k~mixinClass('M', .teller)
say m~queryMixinClass m~baseClass~id
.k~subclass('Heir')~inherit(m)\n";
    assert_eq!(
        printed(&[call, TELLER].concat()),
        "new 1 M\n\
         init M 0 Object 0 M 0 0\n\
         init M 0 K 0 M 0 1\n\
         1 K\n"
    );
}

#[test]
fn a_class_method_init_runs_at_the_second_init_only() {
    let program = "s = .k~subclass('S')
m = .k~mixinClass('M')
::class k
::method init class
  say self~id self~superclass~id self~queryMixinClass arg()
  forward class (super)
";
    assert_eq!(printed(program), "K Object 0 0\nS K 0 0\nM K 0 0\n");
}

#[test]
fn new_makes_a_plain_class_with_the_package_of_its_metaclass() {
    let program = "c = .meta~new('Id', 'a', , 'c')
say c~id c~class~id c~metaClass~id c~superclass~id c~isMetaclass c~got
say (c~package == .context~package) (.class~new('L')~package == .array~package)
say c~hasMethod('NEW') c~subclass('Below')~new~class~id
say .object~subclasses~hasItem(c)
::class meta subclass class
::attribute got get
::method init
  expose got
  got = arg()':'arg(1) arg(2, 'O') arg(3)
  self~init:super
";
    assert_eq!(
        printed(program),
        "Id META META Object 0 3:a 1 c\n1 1\n0 Below\n0\n"
    );
}

#[test]
fn a_failed_subclass_leaves_none_unless_its_init_failed() {
    let classes = "
::class k
::class fails
::method init class
  .local[self~id] = self
  if self~id \\== 'FAILS' then raise syntax 93.900 array('no')
  forward class (super)
::class raises
::method supplier
  raise syntax 93.900 array('no')
";
    let calls = [
        ".k~subclass(\"S\", , .array~of(.object~new))",
        ".k~subclass(\"S\", , .array~of(\"if then\"))",
        ".k~mixinClass(\"S\", , .raises~new)",
        ".k~subclass(\"S\", , .nil)",
        "1 / (.k~subclasses~items = 0)",
        ".fails~subclass(\"S\")",
        "1 / (.fails~subclasses~items = 1)",
    ];
    assert_eq!(
        codes(classes, &calls),
        ["93.974", "35.929", "93.900", "97.1", "-", "93.900", "-"]
    );
}

#[test]
fn nil_hides_an_inherited_class_method() {
    let program = "s = .k~subclass('S', , .table~new~~put(.nil, 'km')~~put('return 1', 'own'))
say .k~hasMethod('KM') s~hasMethod('KM') s~subclass('T')~hasMethod('KM') s~own
::class k
::method km class
";
    assert_eq!(printed(program), "1 0 0 1\n");
}

#[test]
fn the_arguments_are_checked() {
    let classes = "::class k\n::class text subclass class\n::method new class\n  return 'text'\n
::class none subclass class\n::method new class\n";
    let calls = [
        ".k~subclass",
        ".k~subclass(.nil)",
        ".k~mixinClass(.object~new)",
        ".k~subclass(\"S\", .nil)",
        ".k~subclass(\"S\", .k)",
        ".k~mixinClass(\"S\", \"x\")",
        ".k~subclass(\"S\", .text)",
        ".k~subclass(\"S\", .none)",
        ".class~new",
        ".class~new(, 1)",
        ".class~new(.nil)",
        ".class~new(\"S\", 1)",
        ".k~enhanced",
        ".k~enhanced(, 1)",
        ".k~enhanced(.nil)",
        ".k~enhanced(.array~of(.object~new))",
        ".k~subclass(12)",
        ".k~subclass(\"\")",
    ];
    assert_eq!(
        codes(classes, &calls),
        [
            "88.901", "88.909", "88.909", "99.927", "99.927", "99.927", "99.927", "99.927",
            "93.901", "88.901", "88.909", "93.902", "93.901", "88.901", "97.1", "93.974", "-", "-"
        ]
    );
}

/// `class.class.deviation.32`, and the plain class that would come to stand below itself.
#[test]
fn a_metaclass_that_answers_a_class_in_use_ends_the_program() {
    for reused in [".array", ".k", ".local~plain"] {
        let program = format!(
            ".local~plain = .meta~new('P')
say 'before'
if '{reused}' == '.local~plain' then x = .local~plain~subclass('S'); else x = .k~subclass('S', .meta)
say 'after'
::class k
::class meta subclass class
::method new class
  if arg(1) = 'P' then forward class (super)
  return {reused}
"
        );
        let outcome = run_program("/reused.rex", program.into_bytes(), Invocation::none());
        assert_eq!(outcome.exit_code, 120, "{reused}: {outcome:?}");
        assert_eq!(outcome.stdout, b"before\n", "{reused}");
    }
}

#[test]
fn enhanced_adds_its_methods_before_new_runs() {
    let program = "t = .table~new
t['help'] = 'return \"help\"'
t['BASE'] = 'return \"added >\" self~base:super'
t['GONE'] = .nil
t['m'] = .method~new('', 'return super~id')
o = .k~enhanced(t, 1, , 3)
say o~class~id o~base o~hasMethod('GONE') o~m o~instanceMethod('M')~scope~isNil
.k~define('GONE', 'return 1')
.k~define('LATER', 'return \"later\"')
say o~hasMethod('GONE') o~later .k~new~hasMethod('HELP')
::class k
::method new class
  say 'new' self~id self~superclass~id arg()
  forward class (super)
::method init
  say 'init' self~class~id arg() arg(2, 'E')
  if self~hasMethod('HELP') then say self~help
::method base
  return 'base'
::method gone
";
    assert_eq!(
        printed(program),
        "new Enhanced Subclass K 3\n\
         init Enhanced Subclass 3 0\n\
         help\n\
         K added > base 0 K 1\n\
         new K Object 0\n\
         init K 0 0\n\
         0 later 0\n"
    );
}

#[test]
fn enhanced_leaves_an_object_that_it_did_not_make_alone() {
    let classes = "::class odd\n::method new class\n  return .k~new\n::class k
::class silent\n::method new class\n";
    let program =
        "o = .odd~enhanced(.table~new~~put('return 1', 'HI'))\nsay o~class~id o~hasMethod('HI')\n";
    assert_eq!(printed(&[program, classes].concat()), "K 0\n");
    assert_eq!(
        codes(classes, &[".silent~enhanced(.table~new)"]),
        ["91.999"]
    );
}

#[test]
fn an_enhanced_metaclass_makes_a_class() {
    let program = "c = .meta~enhanced(.table~new~~put('return super~id', 'HI'), 'C')
say c~id c~class~id c~hi c~greet c~subclass('D')~greet
::class meta subclass class
::method greet
  return 'hello from' self~id
";
    assert_eq!(printed(program), "C META META hello from C hello from D\n");
}

/// At the end of a program the objects come first. The classes follow by their
/// places, also those that the program made while it ran.
#[test]
fn the_end_sends_uninit_to_objects_and_then_to_classes_by_place() {
    let program = ".local~b = .k~subclass('B')
.local~a = .k~subclass('A')
.local~d = .k~mixinClass('D')
.local~object = .z~new
held_by_a_variable = .k~subclass('E')
say 'main'
::class k
::method uninit class
  say self~id
::class c subclass k
::class z
::method uninit
  say 'an object'
";
    assert_eq!(printed(program), "main\nan object\nD\nE\nK\nA\nB\nC\n");
}
