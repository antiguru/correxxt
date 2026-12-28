use super::*;
use crate::loaded::LoadedProgram;

#[test]
fn a_repeated_package_local_miss_is_invalidated_by_a_write() {
    let mut interp = Interp::new();
    let parsed = correxxt_parse::parse_program(b"nop\n".to_vec()).expect("it parses");
    let program = interp
        .programs
        .insert(std::rc::Rc::new(LoadedProgram::from(parsed)));
    let package = interp.held_package_object(Package::Program(program));
    let local = interp.package_local(package);
    for _ in 0..2 {
        assert!(matches!(
            interp.package_local_symbol(program, b"REPEATEDMISS"),
            Ok(hash::DirectoryEntry::Absent)
        ));
    }
    assert_eq!(interp.package_local_miss.program, Some(program));
    assert_eq!(interp.package_local_miss.name, b"REPEATEDMISS");
    let value = interp.text(b"found");
    hash::directory_put(&mut interp, local, b"REPEATEDMISS", value).expect("puts");
    assert!(matches!(
        interp.package_local_symbol(program, b"REPEATEDMISS"),
        Ok(hash::DirectoryEntry::Found(found)) if found == value
    ));
}

/// The article rule, both ways round, because a version that always says
/// `a ` renders `a Array` and one that always says `an ` renders `an
/// StringTable`.
#[test]
fn the_default_object_name_picks_its_article_by_the_ids_first_letter() {
    assert_eq!(default_object_name("StringTable"), b"a StringTable");
    assert_eq!(default_object_name("Array"), b"an Array");
    assert_eq!(default_object_name("RexxContext"), b"a RexxContext");
}

/// Every name the oracle's `.environment` and `.local` hold either
/// resolves here or fails loudly -- never the dotted-text fallback, which for one of these
/// names would be a silent wrong answer at rc 0.
#[test]
fn every_name_the_oracle_answers_resolves_or_is_loud() {
    let mut interp = Interp::new();
    for name in ENVIRONMENT_SEQUENCE.iter().chain(LOCAL_SEQUENCE.iter()) {
        let dotted = format!(".{name}").into_bytes();
        match interp.dot_variable(&dotted) {
            Err(Failure::Loud(_)) => {}
            Err(other) => panic!(".{name} failed with {other:?} rather than loudly"),
            Ok(value) => {
                let text = interp.to_text(value).to_vec();
                assert_ne!(
                    text, dotted,
                    ".{name} fell back to its own text, which is what the \
                     oracle answers only for a name it does not resolve"
                );
            }
        }
    }
    let undefined = interp
        .dot_variable(b".FUNNYCONST")
        .expect("a name neither directory holds falls back rather than failing");
    assert_eq!(interp.to_text(undefined).to_vec(), b".FUNNYCONST".to_vec());
}

/// The environment holds the classes the registry registered, and the
/// entries added by hand.
#[test]
fn the_environment_holds_the_native_classes_and_the_hand_registered_entries() {
    let mut interp = Interp::new();
    let array = interp.classes().lookup("Array").expect("Array is native");
    assert_eq!(interp.dot_variable(b".ARRAY").expect("resolves"), array);
    assert_eq!(interp.dot_variable(b".NIL").expect("resolves"), ObjRef::NIL);
    let true_value = interp.dot_variable(b".TRUE").expect("resolves");
    assert_eq!(interp.to_text(true_value).to_vec(), b"1".to_vec());
    let environment = interp.dot_variable(b".ENVIRONMENT").expect("resolves");
    assert_eq!(
        interp.to_text(environment).to_vec(),
        b"The Environment Directory".to_vec()
    );
    // The rendering is an assigned `~objectName` and says nothing about
    // what the object is; its class is what makes it a directory rather
    // than a labelled blob, so both are asserted.
    let directory = interp
        .classes()
        .lookup("Directory")
        .expect("Directory is native");
    let object = interp.heap.get(environment).expect("a rooted directory");
    let Body::Instance { class, .. } = &object.body else {
        panic!("the environment is a Directory instance with a store")
    };
    assert_eq!(*class, directory);
    let local = interp.dot_variable(b".LOCAL").expect("resolves");
    assert_eq!(
        interp.to_text(local).to_vec(),
        b"The Local Directory".to_vec()
    );
    // `.environment` holds itself, which is what makes the entry above a
    // registration rather than a rendering special case.
    assert_eq!(
        interp.dot_variable(b".ENVIRONMENT").expect("resolves"),
        environment
    );
    assert_ne!(environment, local);
}
/// The names and order the bootstrap leaves in both directories are the
/// insertion sequence, and no entry is still owed.
///
/// The expected order is read from `sequence/`, a copy that is
/// independent of [`ENVIRONMENT_SEQUENCE`] and [`LOCAL_SEQUENCE`] so that a
/// change to either list is noticed. It pins this implementation's own
/// sequence as an implementation check. The spec declares the order of the
/// interpreter's own entries unspecified, so a change of the order updates
/// these files and is no spec change.
#[test]
fn the_bootstrap_leaves_its_names_in_the_insertion_sequence() {
    let mut interp = Interp::new();
    interp
        .bootstrap_library()
        .expect("the library bootstrap runs");
    for (dotted, pinned, sequence) in [
        (
            b".ENVIRONMENT".as_slice(),
            include_str!("sequence/environment.txt"),
            ENVIRONMENT_SEQUENCE,
        ),
        (
            b".LOCAL".as_slice(),
            include_str!("sequence/local.txt"),
            LOCAL_SEQUENCE,
        ),
    ] {
        let pinned: Vec<&str> = pinned.lines().collect();
        assert_eq!(pinned, sequence, "the lists and the pinned files agree");
        let directory = interp.dot_variable(dotted).expect("resolves");
        let caller = interp.caller();
        let indexes = interp
            .send_message(directory, b"ALLINDEXES", None, &[], caller)
            .expect("answers")
            .expect("answers a value");
        let names: Vec<String> = interp
            .array_slots_of(indexes)
            .expect("an array")
            .into_iter()
            .flatten()
            .map(|index| String::from_utf8_lossy(&interp.to_text(index)).into_owned())
            .collect();
        assert_eq!(names, pinned, "{}", String::from_utf8_lossy(dotted));
        let seed = interp.hash_seed;
        let owed: Vec<&str> = sequence
            .iter()
            .copied()
            .filter(|name| {
                matches!(
                    hash::directory_get(
                        &mut interp,
                        directory,
                        hash::Key::new(seed, name.as_bytes()),
                        None
                    ),
                    Ok((hash::DirectoryEntry::Owed, _))
                )
            })
            .collect();
        assert_eq!(
            owed,
            Vec::<&str>::new(),
            "{}",
            String::from_utf8_lossy(dotted)
        );
    }
}

/// **Every method `Directory`'s own table holds answers on `.environment`
/// and on `.local` what it answers on a `.Directory~new` holding the same
/// entries in the same order**, enumerated from the registry rather than
/// listed: each name resolves to the method a new `Directory` resolves to,
/// and the same sends, in the same order, print the same answers on both.
#[test]
fn every_directory_method_answers_on_both_directories_as_on_a_copy() {
    let mut interp = Interp::new();
    interp
        .bootstrap_library()
        .expect("the library bootstrap runs");
    let class = interp
        .classes()
        .lookup("Directory")
        .expect("Directory is native");
    let names = interp.classes().own_method_names(class);
    assert!(
        names.contains("HASENTRY") && names.contains("[]="),
        "the registry's Directory table is not the one this test is about: {names:?}"
    );
    let fresh = interp.classes().instance_view(class);
    // `EMPTY` last, since it takes the contents out.
    let mut ordered: Vec<&String> = names.iter().filter(|name| *name != "EMPTY").collect();
    ordered.extend(names.iter().filter(|name| *name == "EMPTY"));
    let mut sends = String::new();
    for name in ordered {
        let arguments = match name.as_str() {
            "ALLINDEXES" | "ALLITEMS" | "EMPTY" | "INIT" | "ISEMPTY" | "ITEMS" | "MAKEARRAY"
            | "SUPPLIER" => "",
            "AT" | "[]" | "ENTRY" | "HASENTRY" | "HASINDEX" | "REMOVE" | "REMOVEENTRY"
            | "UNSETMETHOD" => "'ZZ'",
            "HASITEM" | "INDEX" | "REMOVEITEM" => "'zz value'",
            "PUT" | "[]=" => "'zz value', 'ZZ'",
            "SETENTRY" => "'ZZ', 'zz value'",
            "SETMETHOD" => "'ZZ', 'return \"zz method\"'",
            "UNKNOWN" => "'ZZ', .array~new",
            other => panic!("Directory's table holds {other}, which this test has no call for"),
        };
        for dotted in [b".ENVIRONMENT".as_slice(), b".LOCAL".as_slice()] {
            let receiver = interp.dot_variable(dotted).expect("resolves");
            let Some(Body::Instance { behaviour, .. }) =
                interp.heap.get(receiver).map(|object| &object.body)
            else {
                panic!(
                    "{} is not a Directory instance",
                    String::from_utf8_lossy(dotted)
                );
            };
            let behaviour = *behaviour;
            assert_eq!(
                interp.classes().find(behaviour, name),
                interp.classes().find(fresh, name),
                "{}~{name} resolves to a different method than a new Directory's",
                String::from_utf8_lossy(dotted)
            );
        }
        sends.push_str(&format!(
            "r['ZZ'] = 'zz value'\ndrop result\nr~\"{name}\"({arguments})\n\
             if var('RESULT') then say '{name}' show(result, r)\n\
             else say '{name} answers nothing'\n"
        ));
    }
    let report = "say 'final' r~items show(r~allIndexes, r)\nexit 0\n\
                  show: procedure\n\
                  \x20 use arg value, receiver\n\
                  \x20 if receiver == value then return 'the receiver'\n\
                  \x20 if value~isA(.Array) then return 'array' value~items value~makeString('L', '|')\n\
                  \x20 if value~isA(.Supplier) then do\n\
                  \x20   out = 'supplier'\n\
                  \x20   do while value~available\n\
                  \x20     out = out value~index'='value~item~string\n\
                  \x20     value~next\n\
                  \x20   end\n\
                  \x20   return out\n\
                  \x20 end\n\
                  \x20 return value~string\n";
    for (directory, sequence, prepare) in [
        ("environment", ENVIRONMENT_SEQUENCE, ""),
        ("local", LOCAL_SEQUENCE, ".local['STDQUE'] = 'q'\n"),
    ] {
        // The copy is filled from the sequence list, each value read as
        // `.NAME` rather than by a send to the directory, and `LOCAL` --
        // `.environment`'s method-table entry -- goes in as a method.
        let contents: Vec<&str> = sequence
            .iter()
            .copied()
            .filter(|name| *name != "LOCAL")
            .collect();
        let method = if sequence.contains(&"LOCAL") {
            "r~setMethod('LOCAL', 'return .local')\n"
        } else {
            ""
        };
        let copy = format!(
            "list = '{}'\n\
             r = .Directory~new\n\
             do i = 1 to words(list)\n\
             \x20 name = word(list, i)\n\
             \x20 if name == 'STDQUE' then r[name] = 'q'\n\
             \x20 else r[name] = value('.'name)\n\
             end\n\
             {method}",
            contents.join(" ")
        );
        let original = format!("{prepare}r = .{directory}\n");
        let mut transcripts = Vec::new();
        for setup in [original, copy] {
            let source = format!("{setup}{sends}{report}");
            let outcome =
                crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
            let stderr = String::from_utf8_lossy(&outcome.stderr).into_owned();
            assert_eq!(outcome.exit_code, 0, ".{directory}: {stderr}");
            assert!(stderr.is_empty(), ".{directory}: {stderr}");
            transcripts.push(String::from_utf8_lossy(&outcome.stdout).into_owned());
        }
        assert!(
            transcripts[1].lines().count() > names.len(),
            ".{directory}'s copy printed too little to compare: {}",
            transcripts[1]
        );
        assert_eq!(
            transcripts[0], transcripts[1],
            ".{directory} answered differently from a Directory holding its entries"
        );
    }
}

/// A native method's class search over its program refuses an entry this
/// crate does not build in the program's own local, where a class beside it
/// answers; a missing name answers none.
#[test]
fn a_class_search_from_a_program_refuses_an_owed_entry() {
    let mut interp = Interp::new();
    let parsed = correxxt_parse::parse_program(b"nop\n".to_vec()).expect("it parses");
    let program = interp
        .programs
        .insert(std::rc::Rc::new(LoadedProgram::from(parsed)));
    let package = interp
        .package_object(Package::Program(program))
        .expect("a fresh program's package");
    let local = interp.package_local(package);
    let owed = interp.environment_model().owed[0];
    let array = interp.classes().lookup("Array").expect("Array is native");
    hash::directory_put(&mut interp, local, b"OWEDCLASS", owed).expect("puts");
    hash::directory_put(&mut interp, local, b"FOUNDCLASS", array).expect("puts");
    assert_eq!(
        interp.class_in_program(program, b"FOUNDCLASS").ok(),
        Some(Some(array))
    );
    assert!(matches!(
        interp.class_in_program(program, b"OWEDCLASS"),
        Err(Failure::Loud(_))
    ));
    assert_eq!(
        interp.class_in_program(program, b"NOSUCHCLASS").ok(),
        Some(None)
    );
}

/// A trace destination whose `n`th `LINEOUT` sends `ITEMS` to a Stem built
/// by `List`'s `NEW`, which this crate refuses (rc 120): entry 82 of
/// `corpus/oracle-crashes.txt`, so these runs have no oracle half.
fn refusing_destination(n: u32) -> String {
    format!(
        "::class refusing\n\
         ::method init\n  expose n\n  n = 0\n\
         ::method lineout\n  expose n\n  n = n + 1\n\
         \x20 if n = {n} then do\n\
         \x20   k = .class~subclass('MB')\n\
         \x20   k~define('MAKE', .list~instanceMethod('NEW'))\n\
         \x20   x = .stem~subclass('S', k)~make~items\n\
         \x20 end\n  return 0\n"
    )
}

#[test]
fn a_traced_formatter_formats_standard_error_without_tracing_itself() {
    let source = r#".traceObject~setMakeString(.methods['FORMAT'])
x = 1
say 'done'
::options trace r
::method format
  use arg traceObject
  return '*' traceObject['TRACELINE']
"#;
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.stdout, b"done\n");
    assert_eq!(
        String::from_utf8(outcome.stderr).expect("the trace is text"),
        concat!(
            "     1 *-* .traceObject~setMakeString(.methods['FORMAT'])\n",
            "*      2 *-* x = 1\n",
            "*        >>>   \"1\"\n",
            "*      3 *-* say 'done'\n",
            "*        >>>   \"done\"\n",
        )
    );
}

/// The `TraceObject`s of the lines one clause traces carry frames whose
/// `TRACELINE` is one string, rendered once for the clause; another
/// clause renders its own. Which strings are one object is unspecified
/// (Deviation 4), so sharing it is the implementation's to choose; the
/// pinned oracle answers a fresh string for each frame.
#[test]
fn the_frames_of_one_clauses_trace_lines_share_its_traceback_line() {
    let source = r#"d = .collect~new
.traceOutput~destination(d)
trace i
x = 1 + 2 + 3 + 'a literal longer than a string kept inline'~length
trace off
.traceOutput~destination(.stderr)
do line over d~seen
  say line
end
::class collect
::method init
  expose seen
  seen = .array~new
::method seen
  expose seen
  return seen
::method lineout
  expose seen
  use arg t
  frame = t['STACKFRAME']
  seen~append(frame['TRACELINE']~identityHash'|'frame['LINE'])
  return 0
"#;
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    let stdout = String::from_utf8(outcome.stdout).expect("the hashes are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    let mut hashes: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        std::collections::BTreeMap::new();
    let mut lines = 0;
    for record in stdout.lines() {
        let (hash, line) = record.split_once('|').expect("hash|line");
        hashes.entry(line).or_default().insert(hash);
        lines += 1;
    }
    // The clause's `*-*` line, five `>L>` and `>M>` lines, three `>O>`, the
    // `>>>` and the `>=>`, then `trace off`'s own line.
    assert_eq!(lines, 12, "{stdout}");
    assert_eq!(hashes["4"].len(), 1, "{stdout}");
    assert_eq!(hashes["5"].len(), 1, "{stdout}");
    assert_ne!(hashes["4"], hashes["5"], "{stdout}");
}

/// A trace destination that keeps each line's frame `TRACELINE`, bracketed,
/// for the program to print once tracing is off.
const TRACELINE_COLLECTOR: &str = "::class collect
::method init
  expose seen
  seen = .array~new
::method seen
  expose seen
  return seen
::method lineout
  expose seen
  use arg t
  seen~append('['t['STACKFRAME']['TRACELINE']']')
  return 0
";

/// Runs `body`, which traces into a `collect` destination as `d`, and answers
/// the `TRACELINE`s that destination kept.
fn collected_trace_lines(body: &str) -> Vec<String> {
    let source = format!(
        "d = .collect~new\n.traceOutput~destination(d)\n{body}\n\
         .traceOutput~destination(.stderr)\ndo line over d~seen\n  say line\nend\nexit\n\
         {TRACELINE_COLLECTOR}"
    );
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    let stdout = String::from_utf8(outcome.stdout).expect("the lines are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    stdout.lines().map(str::to_owned).collect()
}

/// Two routines whose clauses sit at the same line, index and margin of
/// their own sources render their own traceback lines. The lines are the
/// pinned oracle's for the same program.
#[test]
fn clauses_of_two_programs_at_one_position_render_their_own_traceback_lines() {
    let lines = collected_trace_lines(
        "r1 = .routine~new('r1', 'trace i; nop; return 1 + 1')\n\
         r2 = .routine~new('r2', 'nop; trace i; return 2')\n\
         x = r1~call\nx = r2~call",
    );
    let mut expected = vec!["[     1 *-* trace i;]", "[     1 *-* nop;]"];
    expected.extend(["[     1 *-* return 1 + 1]"; 6]);
    expected.extend(["[     1 *-* return 2]"; 3]);
    assert_eq!(lines, expected);
}

/// Two clauses on one line render their own traceback lines. The lines are
/// the pinned oracle's for the same program.
#[test]
fn two_clauses_on_one_line_render_their_own_traceback_lines() {
    let lines = collected_trace_lines("trace i\na = 1 + 2; b = 3 + 4\ntrace off");
    let mut expected = vec!["[     4 *-* a = 1 + 2;]"; 6];
    expected.extend(["[     4 *-* b = 3 + 4]"; 6]);
    expected.push("[     5 *-* trace off]");
    assert_eq!(lines, expected);
}

/// A clause traced again at another indent renders its traceback line again:
/// the three `RETURN`s of a recursion are one clause at three call depths,
/// traced one after the other. The lines are the pinned oracle's for the same
/// program.
#[test]
fn a_clause_traced_at_another_indent_renders_its_traceback_line_again() {
    let source = r#"d = .collect~new
.traceOutput~destination(d)
trace r
call r 2
trace off
.traceOutput~destination(.stderr)
do line over d~seen
  say line
end
exit
r: procedure
  arg n
  if n > 0 then call r n - 1
  return
::class collect
::method init
  expose seen
  seen = .array~new
::method seen
  expose seen
  return seen
::method lineout
  expose seen
  use arg t
  seen~append('['t['STACKFRAME']['TRACELINE']']')
  return 0
"#;
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    let stdout = String::from_utf8(outcome.stdout).expect("the lines are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    let returns: Vec<&str> = stdout
        .lines()
        .filter(|line| line.contains("return"))
        .collect();
    assert_eq!(
        returns,
        [
            "[    14 *-*               return]",
            "[    14 *-*         return]",
            "[    14 *-*   return]",
        ],
        "{stdout}"
    );
}

/// Two method bodies on one line each trace their own first clause, the one
/// straight after the other: the clauses share the program, the line, the
/// clause index and the indent, and differ only in the body. The lines are the
/// pinned oracle's for the same program.
#[test]
fn a_clause_of_another_body_on_the_same_line_renders_its_own_traceback_line() {
    let source = r#"d = .collect~new
.traceOutput~destination(d)
o = .t~new
x = o~a
.traceOutput~destination(.stderr)
do line over d~seen
  say line
end
exit
::class collect
::method init
  expose seen
  seen = .array~new
::method seen
  expose seen
  return seen
::method lineout
  expose seen
  use arg t
  seen~append('['t['STACKFRAME']['TRACELINE']']')
  return 0
::options trace r
::class t
::method a; return self~b; ::method b; return 'bbbbbb'
"#;
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    let stdout = String::from_utf8(outcome.stdout).expect("the lines are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    let traced: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("[    24 "))
        .collect();
    assert_eq!(
        traced,
        [
            "[    24 *-* return self~b;]",
            "[    24 *-* return self~b;]",
            "[    24 *-* return 'bbbbbb']",
            "[    24 *-* return 'bbbbbb']",
            "[    24 *-* return 'bbbbbb']",
            "[    24 *-* return 'bbbbbb']",
            "[    24 *-* return self~b;]",
            "[    24 *-* return self~b;]",
        ],
        "{stdout}"
    );
}

/// A body a package's `::OPTIONS TRACE` announces with `>I>` reports its own
/// first clause as that line's frame, at the margin, wherever the sending
/// clause stands: here a clause of the main program inside two blocks, a
/// method's clause, and a routine's call. The lines are the pinned oracle's for
/// the same program.
#[test]
fn an_announced_body_reports_its_first_clause_as_its_entry_frame() {
    let source = r#"d = .collect~new
.traceOutput~destination(d)
do 1
  if 1 then do
    x = .t~new~a
    x = .t~new~b
    call r
  end
end
.traceOutput~destination(.stderr)
do line over d~seen
  say line
end
exit
::class collect
::method init
  expose seen
  seen = .array~new
::method seen
  expose seen
  return seen
::method lineout
  expose seen
  use arg t
  if t['TRACELINE']~pos('>I>') > 0 then
    seen~append('['t['STACKFRAME']['TRACELINE']'] 't['STACKFRAME']['LINE'])
  return 0
::options trace r
::class t
::method a
  expose q
  return 'aaa'
::method b
  return self~a
::routine r
  nop
"#;
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    let stdout = String::from_utf8(outcome.stdout).expect("the lines are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            "[    31 *-* expose q] 31",
            "[    34 *-* return self~a] 34",
            "[    31 *-* expose q] 31",
            "[    36 *-* nop] 36",
        ],
        "{stdout}"
    );
}

/// A package made at run time announces its prologue with its first clause as
/// the `>I>` line's frame, and a `::CONSTANT` expression it installs, which
/// runs no clause of a body, with its directive. Both lines are the pinned
/// oracle's for the same program.
#[test]
fn a_package_prologue_and_a_constant_expression_report_their_own_entry_frames() {
    let source = r#"d = .collect~new
.traceOutput~destination(d)
lines = .array~of('nop', '::options trace r', '::class t public', '::constant k (1 + 2)')
p = .package~new('x', lines)
.traceOutput~destination(.stderr)
do line over d~seen
  say line
end
exit
::class collect
::method init
  expose seen
  seen = .array~new
::method seen
  expose seen
  return seen
::method lineout
  expose seen
  use arg t
  if t['TRACELINE']~pos('>I>') > 0 then seen~append(t['STACKFRAME']['TRACELINE'])
  return 0
"#;
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    let stdout = String::from_utf8(outcome.stdout).expect("the lines are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{stdout}");
    assert_eq!(lines[0], "     4 *-* ::constant k (1 + 2)", "{stdout}");
    assert_eq!(lines[1], "     1 *-* nop", "{stdout}");
}

/// Runs `body`, which traces into a `collect` destination as `d`, followed by
/// the directives `directives`, and answers the marker, the `TRACELINE` and
/// the `LINE` of the frame of each `>I>` and `<I<` line.
fn invocation_frames(body: &str, directives: &str) -> Vec<String> {
    let source = format!(
        "d = .collect~new\n.traceOutput~destination(d)\n{body}\n\
         .traceOutput~destination(.stderr)\ndo line over d~seen\n  say line\nend\nexit\n\
         ::class collect\n::method init\n  expose seen\n  seen = .array~new\n\
         ::method seen\n  expose seen\n  return seen\n::method lineout\n  expose seen\n\
         \x20 use arg t\n  marker = left(strip(t~makeString), 3)\n\
         \x20 if marker == '>I>' | marker == '<I<' then do\n\
         \x20   f = t['STACKFRAME']\n    seen~append(marker '['f['TRACELINE']'] 'f['LINE'])\n  end\n\
         \x20 return 0\n{directives}"
    );
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    let stdout = String::from_utf8(outcome.stdout).expect("the lines are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    stdout.lines().map(str::to_owned).collect()
}

/// An announced body with no clause, a method's or a package prologue's, has
/// `>I>` and `<I<` frames with no `TRACELINE` and the line 1. The lines are
/// the pinned oracle's for the same program.
#[test]
fn an_announced_body_with_no_clause_reports_no_clause_as_its_entry_frame() {
    let frames = invocation_frames(
        ".t~new~m\np = .package~new('x', .array~of('::options trace r', '::routine z'))",
        "::options trace r\n::class t\n::method m\n",
    );
    assert_eq!(
        frames,
        [
            ">I> [The NIL object] 1",
            "<I< [The NIL object] 1",
            ">I> [The NIL object] 1",
            "<I< [The NIL object] 1",
        ]
    );
}

/// A body that its own `TRACE` announces reports its first clause as the
/// `>I>` line's frame, here an `EXPOSE` before the `TRACE`, and its last
/// clause as the `<I<` line's. The lines are the pinned oracle's for the same
/// program.
#[test]
fn a_body_its_trace_instruction_announces_reports_its_first_clause() {
    let frames = invocation_frames(
        "x = .t~new~m\nx = .t~new~n",
        "::class t\n::method m\n  expose z\n  trace r\n  return 2\n\
         ::method n\n  trace r\n  return 3\n",
    );
    assert_eq!(
        frames,
        [
            ">I> [    28 *-* expose z] 28",
            "<I< [    30 *-* return 2] 30",
            ">I> [    32 *-* trace r] 32",
            "<I< [    33 *-* return 3] 33",
        ]
    );
}

/// Runs `source` with [`refusing_destination`] appended, and asserts the
/// refusal ends the run: its exit status, its stderr line, and no `after`.
fn assert_delivery_refusal_ends_the_run(source: &str, n: u32) {
    let source = format!("{source}{}", refusing_destination(n));
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    let stdout = String::from_utf8_lossy(&outcome.stdout);
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(
        outcome.exit_code,
        crate::NOT_IMPLEMENTED_EXIT,
        "stdout {stdout:?} stderr {stderr:?}"
    );
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "correxxt: method \"ITEMS\" of a \"S\" built without its store is not implemented\n"
    );
}

/// The refusal meets a routine's `<I<`, after its last clause: its caller
/// raises it.
#[test]
fn a_refusal_delivering_an_exit_line_reaches_the_caller() {
    assert_delivery_refusal_ends_the_run(
        ".traceOutput~destination(.refusing~new)\n\
         call r\n\
         say 'after'\n\
         ::routine r\n\
         trace l\n\
         return\n",
        2,
    );
}

/// The refusal meets the `<I<` of a started activity's own method, which
/// has no caller there: the activity ends with it.
#[test]
fn a_refusal_delivering_a_started_methods_exit_line_ends_its_activity() {
    assert_delivery_refusal_ends_the_run(
        ".traceOutput~destination(.refusing~new)\n\
         m = .k~new~start('m')\n\
         r = m~result\n\
         say 'after'\n\
         ::class k\n\
         ::method m\n  trace l\n  return 1\n",
        2,
    );
}

/// The refusal meets the `>I>` of a REPLY's empty rest, which runs no
/// clause at all.
#[test]
fn a_refusal_delivering_an_empty_rests_entry_line_ends_its_activity() {
    assert_delivery_refusal_ends_the_run(
        ".traceOutput~destination(.refusing~new)\n\
         t = .k~new\n\
         t~one\n\
         call syssleep 0.1\n\
         say 'after'\n\
         ::class k\n\
         ::method one\n  forward message \"onetwo\"\n\
         ::method onetwo\n  trace l\n  reply\n",
        3,
    );
}

/// A package table whose `StringTable` cannot be made is that failure, not an
/// absent table.
#[test]
fn a_package_table_that_cannot_be_made_fails() {
    let mut interp = Interp::new();
    let program = correxxt_parse::parse_program(b"nop".to_vec()).expect("a trivial program parses");
    let program = interp
        .programs
        .insert(std::rc::Rc::new(LoadedProgram::from(program)));
    let package = interp.held_package_object(Package::Program(program));
    let string_table = interp
        .classes()
        .lookup("StringTable")
        .expect("StringTable is native");
    interp.classes().mark_abstract(string_table);
    assert!(matches!(
        interp.package_string_table_for_write(package, PackageTable::Routines),
        Err(Failure::Raised(_))
    ));
}

/// Runs `body`, which traces into a `collect` destination as `d`, followed by
/// the directives `directives`, and answers the `TRACELINE` and the `LINE` of
/// the frame of each `<I<` line.
fn exit_frames(body: &str, directives: &str) -> Vec<String> {
    let source = format!(
        "d = .collect~new\n.traceOutput~destination(d)\n{body}\n\
         .traceOutput~destination(.stderr)\ndo line over d~seen\n  say line\nend\nexit\n\
         ::class collect\n::method init\n  expose seen\n  seen = .array~new\n\
         ::method seen\n  expose seen\n  return seen\n::method lineout\n  expose seen\n\
         \x20 use arg t\n  if pos('<I<', t~makeString) > 0 then do\n\
         \x20   f = t['STACKFRAME']\n    seen~append('['f['TRACELINE']'] 'f['LINE'])\n  end\n\
         \x20 return 0\n{directives}"
    );
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    let stdout = String::from_utf8(outcome.stdout).expect("the lines are text");
    assert_eq!(outcome.exit_code, 0, "{stdout}");
    stdout.lines().map(str::to_owned).collect()
}

/// The `<I<` line's frame shows the clause the body ended on: at the level's
/// own indent once the body ran off its end, or returned or exited from inside
/// a loop or `SELECT` that starts at the level's own indent, an `END` its last
/// loop fell through to, at the `INTERPRET` clause's indent for a `RETURN` in
/// its text, and at the clause's own indent for a failure. The lines are the
/// pinned oracle's for the same program.
#[test]
fn an_exit_frame_shows_the_clause_its_body_ended_on() {
    let frames = exit_frames(
        ".t~new~a\n.t~new~b\nx = .t~new~c\ncall r\nx = .t~new~e\n\
         signal on syntax name failed\n.t~new~f\nfailed: signal off syntax",
        "::class t\n\
         ::method a\n  trace r\n  if 1 then nop\n\
         ::method b\n  trace r\n  do 1\n    if 1 then nop\n  end\n\
         ::method c\n  trace r\n  do i = 1 to 2\n    if i = 2 then return 1\n  end\n\
         ::method e\n  trace r\n  do 1\n    interpret 'return 5'\n  end\n\
         ::method f\n  trace r\n  do 1\n    if 1 then x = 1 + 'a'\n  end\n\
         ::routine r\n  trace r\n  do 1\n    select; when 1 then exit; end\n  end\n",
    );
    assert_eq!(
        frames,
        [
            "[    34 *-* nop] 34",
            "[    39 *-* end] 39",
            "[    43 *-* return 1] 43",
            "[    58 *-* exit;] 58",
            "[    48 *-*   interpret 'return 5'] 48",
            "[    53 *-*       x = 1 + 'a'] 53",
        ]
    );
}

/// An `EXIT` or `RETURN` leaves the loops, labelled blocks and `SELECT`s
/// holding it and no other block, so the `<I<` line's frame shows it at the
/// indent of the outermost of them, or at its own where none holds it. So does
/// the clause that ran one in an internal call, an internal routine that ran
/// off its end included, or in an `INTERPRET` text. The lines are the pinned
/// oracle's for the same program.
#[test]
fn an_exit_frame_outside_a_loop_keeps_the_clauses_indent() {
    let frames = exit_frames(
        "call r1\ncall r2\ncall r3\ncall r4\ncall r5\ncall r6\nx = .t~new~m",
        "::routine r1\n  trace r\n  if 1 then exit\n\
         ::routine r2\n  trace r\n  do\n    exit\n  end\n\
         ::routine r3\n  trace r\n  if 1 then do\n    do 1\n      exit\n    end\n  end\n\
         ::routine r4\n  trace r\n  do label lab\n    exit\n  end\n\
         ::routine r5\n  trace r\n  if 1 then call sub\n  return\nsub:\n  nop\n\
         ::routine r6\n  trace r\n  if 1 then interpret 'exit'\n\
         ::class t\n::method m\n  trace r\n  if 1 then return 5\n",
    );
    assert_eq!(
        frames,
        [
            "[    32 *-*     exit] 32",
            "[    36 *-*   exit] 36",
            "[    42 *-*       exit] 42",
            "[    48 *-* exit] 48",
            "[    52 *-*     call sub] 52",
            "[    58 *-*     interpret 'exit'] 58",
            "[    62 *-*     return 5] 62",
        ]
    );
}

/// An `EXIT` or `RETURN` that leaves a block with CATCH or FINALLY clauses
/// shows at the indent of the outermost such block, a simple `DO` included,
/// unless a loop holds that block. Where FINALLY clauses ran, the frame still
/// reports the `EXIT`'s or `RETURN`'s line. An `EXIT` in a `CALL ON` handler
/// shows the clause that raised the condition, at the indent of the loop
/// holding it. The lines are the pinned oracle's for the same program.
#[test]
fn an_exit_frame_held_by_a_catch_or_finally_takes_its_blocks_indent() {
    let frames = exit_frames(
        "call h1\ncall h2\ncall h3\ncall h4\ncall h5\ncall h6\ncall h7\ncall h8\ncall h9",
        "::routine h1\n  trace r\n  call on user x name hnd\n  if 1 then raise user x\n  return\n\
         hnd:\n  exit\n\
         ::routine h2\n  trace r\n  call on user x name hnd\n  do 1\n    if 1 then raise user x\n\
         \x20 end\n  return\nhnd:\n  do 1\n    exit\n  end\n\
         ::routine h3\n  trace r\n  if 1 then do\n    exit\n  catch syntax\n    nop\n  end\n\
         ::routine h4\n  trace r\n  do\n    if 1 then exit\n  catch syntax\n    nop\n  end\n\
         ::routine h5\n  trace r\n  if 1 then do\n    exit\n  finally\n    nop\n  end\n\
         ::routine h6\n  trace r\n  do 1\n    if 1 then return 3\n  finally\n    nop\n  end\n\
         ::routine h7\n  trace r\n  if 1 then do\n    do 2\n      exit\n    end\n\
         \x20 catch syntax\n    nop\n  end\n\
         ::routine h8\n  trace r\n  do 1\n    if 1 then do\n      exit\n    catch syntax\n\
         \x20     nop\n    end\n  end\n\
         ::routine h9\n  trace r\n  if 1 then do\n    raise syntax 40.1\n  catch syntax\n\
         \x20   if 1 then return 4\n  end\n",
    );
    assert_eq!(
        frames,
        [
            "[    35 *-*     raise user x] 35",
            "[    43 *-* raise user x] 43",
            "[    53 *-*     exit] 53",
            "[    60 *-* exit] 60",
            "[    67 *-*     exit] 67",
            "[    74 *-* return 3] 74",
            "[    82 *-*     exit] 82",
            "[    91 *-* exit] 91",
            "[   101 *-*     return 4] 101",
        ]
    );
}

/// A `REPLY` shows itself at its own indent, since its body has not ended,
/// and an `EXIT` in an `INTERPRET` text, or in an internal routine that text
/// calls, shows the `INTERPRET` clause at the indent of the loop holding it,
/// as an `EXIT` there would. The `REPLY`'s rest turns tracing off, so
/// it writes no `<I<` line of its own.
#[test]
fn an_exit_frame_after_a_reply_or_an_exit_in_interpret() {
    let frames = exit_frames(
        "say .t~new~g\ncall x\ncall y",
        "::class t\n\
         ::method g\n  trace r\n  do 1\n    if 1 then reply 5\n  end\n  trace off\n\
         ::routine x\n  trace r\n  do 1\n    if 1 then interpret 'exit'\n  end\n\
         ::routine y\n  trace r\n  do 1\n    interpret 'call z'\n  end\n  return\nz:\n  exit\n",
    );
    assert_eq!(
        frames,
        [
            "5",
            "[    30 *-*       reply 5] 30",
            "[    36 *-* interpret 'exit'] 36",
            "[    41 *-* interpret 'call z'] 41",
        ]
    );
}

/// A `RAISE`'s `EXIT` in an `INTERPRET` text, in an internal routine or
/// function a text or the body calls, or in a text inside either, shows the
/// outermost `INTERPRET` or calling clause at its own indent, as a `RETURN`
/// there does. One directly in the body has closed its blocks, as an `EXIT`
/// instruction anywhere does, and an `EXIT` instruction in a text that runs
/// later still shows the `INTERPRET` clause at the level's own indent. The
/// condition is left untrapped, so each `RAISE` ends its routine with a plain
/// `EXIT`.
#[test]
fn an_exit_frame_after_a_raise_exit_in_interpret() {
    let frames = exit_frames(
        "call r\ncall s\ncall t\ncall u\ncall a\ncall b\ncall c\ncall d\ncall p\ncall q",
        "::routine r\n  trace r\n  do 1\n    interpret 'raise user x exit'\n  end\n\
         ::routine s\n  trace r\n  do 1\n    interpret 'call sub'\n  end\n  return\n\
         sub:\n  raise user x exit\n\
         ::routine t\n  trace r\n  do 1\n    interpret 'call sub'\n  end\n  return\n\
         sub:\n  interpret 'raise user x exit'\n\
         ::routine u\n  trace r\n  do 1\n    interpret 'interpret \"raise user x exit\"'\n  end\n\
         ::routine a\n  trace r\n  do 1\n    interpret 'x = f()'\n  end\n  return\n\
         f:\n  raise user x exit 7\n\
         ::routine b\n  trace r\n  do 1\n    x = f()\n  end\n  return\n\
         f:\n  raise user x exit 7\n\
         ::routine c\n  trace r\n  do 1\n    call sub\n  end\n  return\n\
         sub:\n  raise user x exit\n\
         ::routine d\n  trace r\n  do 1\n    x = f()\n  end\n  return\n\
         f:\n  exit 7\n\
         ::routine p\n  trace r\n  do 1\n    raise user x exit\n  end\n\
         ::routine q\n  trace r\n  do 1\n    interpret 'exit'\n  end\n",
    );
    assert_eq!(
        frames,
        [
            "[    36 *-*   interpret 'raise user x exit'] 36",
            "[    41 *-*   interpret 'call sub'] 41",
            "[    49 *-*   interpret 'call sub'] 49",
            "[    57 *-*   interpret 'interpret \"raise user x exit\"'] 57",
            "[    62 *-*   interpret 'x = f()'] 62",
            "[    70 *-*   x = f()] 70",
            "[    78 *-*   call sub] 78",
            "[    86 *-* x = f()] 86",
            "[    94 *-* raise user x exit] 94",
            "[    99 *-* interpret 'exit'] 99",
        ]
    );
}
