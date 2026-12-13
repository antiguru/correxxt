//! The executable half of the Deviations that license a difference from
//! the oracle: each row's program run through the oracle and through
//! both of this crate's engines, with all three descriptors asserted on every
//! side.

#![expect(
    clippy::disallowed_methods,
    reason = "this harness times or bounds real runs"
)]

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use correxxt::{Invocation, Outcome, run_program};
use support::oracle::{CppOutcome, did_not_finish, locate, wrapped_exit_code};

/// One licensed divergence: the program, and what each side answers.
struct LicensedDivergence {
    /// The name the licensing Deviation lists in `corpus/deviations.tsv`,
    /// held equal to this set by
    /// [`the_deviations_table_and_this_table_name_the_same_divergences`].
    name: &'static str,
    program: &'static str,
    /// The exit status both sides give.
    exit_code: i32,
    /// The stderr both sides give, compared raw.
    stderr: &'static str,
    oracle_stdout: &'static str,
    /// What both crate engines give. One field because a row where they
    /// disagreed would be an engine defect rather than a licensed
    /// divergence, and [`the_licensed_divergences_still_diverge_exactly_as_recorded`]
    /// asserts they do not.
    crate_stdout: &'static str,
}

/// The Deviations whose difference from the oracle is licensed, each
/// with the transcript its row records.
const LICENSED_DIVERGENCES: &[LicensedDivergence] = &[
    LicensedDivergence {
        name: "raise-at-trace-stop",
        program: include_str!("../../../corpus/lang/debug_pause_halt_line.rex"),
        exit_code: 0,
        stderr: "",
        oracle_stdout: include_str!("data/debug_pause_halt_line.oracle.out"),
        crate_stdout: include_str!("data/debug_pause_halt_line.crate.out"),
    },
    LicensedDivergence {
        name: "driven-collection-reaches-a-new-object",
        // Eight padding clauses, one short of the nine allocations that reach
        // the oracle's threshold. The padding is the only thing that may sit
        // between `~new` and `drop`: measured, one `say 'built'` either before
        // or after it makes the oracle answer `start / built / uninit ran /
        // after-gc` and both engines agree, three runs each, so the divergence
        // this row records is gone.
        program: "say 'start'\no = .K~new\nz1 = 'pad1'\nz2 = 'pad2'\nz3 = 'pad3'\n\
                  z4 = 'pad4'\nz5 = 'pad5'\nz6 = 'pad6'\nz7 = 'pad7'\nz8 = 'pad8'\n\
                  drop o\ncall gc 'force'\nsay 'after-gc'\n\n\
                  ::class k\n::method uninit\n  say 'uninit ran'\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "start\nafter-gc\nuninit ran\n",
        crate_stdout: "start\nuninit ran\nafter-gc\n",
    },
    LicensedDivergence {
        name: "syswordexp-command-substitution",
        // Deviation 90: correxxt refuses command substitution, which ooRexx's
        // SysWordexp runs.
        program: "signal on syntax name s\nw = SysWordexp('a $(echo b c)')\n\
                  say w~items w[w~items]\nexit\ns: say condition('o')~code\n\
                  ::requires 'rxunixsys' library\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "3 c\n",
        crate_stdout: "40.1\n",
    },
    LicensedDivergence {
        name: "sysstemsort-emptied-by-string",
        // Deviation 37: the sort writes its values back by tail, so a stem a
        // STRING method emptied during the sort holds them again.
        program: "s.0 = 3; s.1 = 'c'; s.2 = 'a'; s.3 = .t~new('b')\n.local~st = s.\n\
                  call SysStemSort 's.'\nsay s.0 s.~items\n\
                  do i = 1 to 3; say i '['s.i']'; end\n\
                  ::class t\n::method init\n  expose v\n  use arg v\n\
                  ::method string\n  expose v\n  .local~st~empty\n  return v\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "S.0 0\n1 [S.1]\n2 [S.2]\n3 [S.3]\n",
        crate_stdout: "S.0 3\n1 [a]\n2 [b]\n3 [c]\n",
    },
    LicensedDivergence {
        name: "first-seek-of-a-transient-stream",
        // `/dev/null` rather than a named pipe: opening a pipe that has no
        // writer for reading waits on the oracle.
        program: "signal on syntax\nsay stream('/dev/null', 'c', 'seek 1')\n\
                  say stream('/dev/null')\nexit\n\
                  syntax: say 'syntax' condition('o')~code\nsay stream('/dev/null')\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "1\nREADY\n",
        crate_stdout: "syntax 93.958\nREADY\n",
    },
    LicensedDivergence {
        name: "do-compare-computed-true",
        program: "do i = .c~new to 3 for 3\n  say 'pass'\nend\nsay 'end'\n\
              ::class c\n::method '+'\n  return self\n\
              ::method '>'\n  return 0 + 1\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "pass\npass\npass\nend\n",
        crate_stdout: "end\n",
    },
    LicensedDivergence {
        name: "do-compare-array-one",
        program: "do i = .c~new to 3 for 3\n  say 'pass'\nend\nsay 'end'\n\
              ::class c\n::method '+'\n  return self\n\
              ::method '>'\n  return .array~of(1)\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "pass\npass\npass\nend\n",
        crate_stdout: "end\n",
    },
    LicensedDivergence {
        name: "do-compare-array-many",
        program: "signal on syntax name h\n\
              do i = .c~new to 3 for 3\n  say 'pass'\nend\nsay 'end'\nexit\n\
              h: say rc\nexit\n\
              ::class c\n::method '+'\n  return self\n\
              ::method '>'\n  return .array~of(1, 2)\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "pass\npass\npass\nend\n",
        crate_stdout: "34\n",
    },
    LicensedDivergence {
        name: "max-min-wide-integer-rounds",
        program: "say max(2, 1111111111) min(1111111111) max(1111111111)\n\
                  say min(2, 1111111111, 3333333333) min(-5, '-1111111111') \
                  max(1, 2, 1111111115)\n\
                  say max(2, 999999999) min(999999999) max(2, 1000000000)\n\
                  numeric form engineering\n\
                  say max(2, 11111111111)\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "1111111111 1111111111 1.11111111E+9\n\
                        2 -1.11111111E+9 1111111115\n\
                        999999999 999999999 1000000000\n\
                        11111111111\n",
        crate_stdout: "1.11111111E+9 1.11111111E+9 1.11111111E+9\n\
                       2 -1.11111111E+9 1.11111112E+9\n\
                       999999999 999999999 1.00000000E+9\n\
                       11.1111111E+9\n",
    },
    LicensedDivergence {
        name: "write-position-after-buffered-read",
        // A line-numbered LINEOUT on a buffered stream, then an unplaced
        // LINEOUT, and after a read another: on a three-line file, and on a
        // 5400-byte file larger than the oracle's 4096-byte buffer. The files
        // sit beside the program, which `materialise` writes into a fresh
        // directory.
        program: "parse source . . me\n\
              d = me~left(me~lastPos('/'))\n\
              f = d || 'small.txt'\n\
              call stream f, 'c', 'open write replace'\n\
              call charout f, 'line1' || '0a'x || 'line2' || '0a'x || 'line3' || '0a'x\n\
              call stream f, 'c', 'close'\n\
              call stream f, 'c', 'open both'\n\
              call lineout f, 'new', 2\n\
              w1 = stream(f, 'c', 'query position write')\n\
              call lineout f, 'tail'\n\
              w2 = stream(f, 'c', 'query position write')\n\
              call linein f\n\
              call lineout f, 'more'\n\
              say 'small' w1 w2 stream(f, 'c', 'query position write') c2x(charin(f, 1, stream(f, 'c', 'query size')))\n\
              call stream f, 'c', 'close'\n\
              g = d || 'big.txt'\n\
              call stream g, 'c', 'open write replace'\n\
              do i = 1 to 600\n\
              \x20 call lineout g, 'L' || i~right(6, 0) || '.'\n\
              end\n\
              call stream g, 'c', 'close'\n\
              call stream g, 'c', 'open both'\n\
              call lineout g, 'new', 2\n\
              w1 = stream(g, 'c', 'query position write')\n\
              call linein g\n\
              call lineout g, 'tail'\n\
              call stream g, 'c', 'close'\n\
              say 'big' w1 stream(g, 'c', 'query size') charin(g, 1, 27)~changestr('0a'x, '|') charin(g, 4092, 27)~changestr('0a'x, '|')\n\
              call stream g, 'c', 'close'\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "small 23 28 33 6C696E65310A6E65770A7461696C0A65330A0000000000000000006D6F72650A\n\
                        big 4101 5400 L000001.|new|002.|L000003.| 55.|L0004tail|000457.|L0004\n",
        crate_stdout: "small 11 16 21 6C696E65310A6E65770A7461696C0A6D6F72650A\n\
                       big 14 5400 L000001.|new|tail|L000003.| 55.|L000456.|L000457.|L0004\n",
    },
    LicensedDivergence {
        name: "relative-seek-from-named-position",
        // A relative SEEK after a write, and a SEEK from the end, on a
        // buffered and on a NOBUFFER stream. The files sit beside the
        // program, which `materialise` writes into a fresh directory.
        program: "parse source . . me\n\
              dir = me~left(me~lastPos('/'))\n\
              do mode over 'both', 'both nobuffer'\n\
              \x20 f = dir || mode~changestr(' ', '_') || '.txt'\n\
              \x20 call stream f, 'c', 'open write replace'\n\
              \x20 call charout f, 'line1' || '0a'x || 'line2' || '0a'x || 'line3' || '0a'x\n\
              \x20 call stream f, 'c', 'close'\n\
              \x20 call stream f, 'c', 'open' mode\n\
              \x20 a = stream(f, 'c', 'seek <1 write')\n\
              \x20 call charout f, 'ab'\n\
              \x20 b = stream(f, 'c', 'query position read')\n\
              \x20 c = stream(f, 'c', 'seek +3 read')\n\
              \x20 d = stream(f, 'c', 'seek =5 write')\n\
              \x20 e = stream(f, 'c', 'seek -2 write')\n\
              \x20 say mode': <1 write' a', read' b', +3 read' c', =5 write' d', -2 write' e\n\
              \x20 call stream f, 'c', 'close'\n\
              end\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "both: <1 write 18, read 1, +3 read 23, =5 write 5, -2 write 3\n\
                        both nobuffer: <1 write 20, read 1, +3 read 25, =5 write 5, -2 write 3\n",
        crate_stdout: "both: <1 write 18, read 1, +3 read 4, =5 write 5, -2 write 3\n\
                       both nobuffer: <1 write 18, read 1, +3 read 4, =5 write 5, -2 write 3\n",
    },
    LicensedDivergence {
        name: "undelivered-address-value-switches-first",
        program: "x = 'oldx'\n\
              y = 'oldy'\n\
              address 'BAR'\n\
              .traceoutput~destination(.sink~new)\n\
              signal on syntax name caught\n\
              trace r\n\
              address value 'FOO'\n\
              trace off\n\
              say 'uncaught' address() x y\n\
              exit\n\
              caught: trace off\n\
              .traceoutput~destination(.output)\n\
              say 'caught' condition('o')~code address() x y\n\
              exit\n\
              ::class sink\n\
              ::method lineout\n\
              \x20use arg line\n\
              \x20if pos('>>>', line) > 0 & pos('\"FOO\"', line) > 0 then raise syntax 93.900\n\
              \x20return 0\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "\x20\x20\x20\x20\x20\x20\x20>>>   \"FOO\"\n\
                       caught 93.900 BAR oldx oldy\n",
        crate_stdout: "\x20\x20\x20\x20\x20\x20\x20>>>   \"FOO\"\n\
                      caught 93.900 FOO oldx oldy\n",
    },
    LicensedDivergence {
        name: "undelivered-parse-result-assigns-later-target",
        program: "x = 'oldx'\n\
              y = 'oldy'\n\
              address 'BAR'\n\
              .traceoutput~destination(.sink~new)\n\
              signal on syntax name caught\n\
              trace r\n\
              parse value 'a b' with x y\n\
              trace off\n\
              say 'uncaught' address() x y\n\
              exit\n\
              caught: trace off\n\
              .traceoutput~destination(.output)\n\
              say 'caught' condition('o')~code address() x y\n\
              exit\n\
              ::class sink\n\
              ::method lineout\n\
              \x20use arg line\n\
              \x20if pos('>>>', line) > 0 & pos('\"a\"', line) > 0 then raise syntax 93.900\n\
              \x20return 0\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "\x20\x20\x20\x20\x20\x20\x20>>>   \"a\"\n\
                       caught 93.900 BAR a oldy\n",
        crate_stdout: "\x20\x20\x20\x20\x20\x20\x20>>>   \"a\"\n\
                      caught 93.900 BAR a b\n",
    },
    LicensedDivergence {
        name: "context-rs-in-interpret",
        program: "address system 'true'\n\
                  interpret \"address system 'exit 4'; say 'in' .rs .context~rs\"\n\
                  say 'out' .rs .context~rs\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "in 1 0\nout 1 1\n",
        crate_stdout: "in 1 1\nout 1 1\n",
    },
    LicensedDivergence {
        name: "target-error-whatever-the-rc",
        program: "signal on syntax name s\n\
                  address system 'echo a; echo b; exit 3' with output using (.Bad~new)\n\
                  say 'ran on' rc\nexit\n\
                  s: say 'trapped' condition('o')~code rc\nexit\n\
                  ::class Bad subclass OutputStream\n::method lineout\n  return 1 / 0\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "ran on 3\n",
        crate_stdout: "trapped 42.3 42\n",
    },
    LicensedDivergence {
        name: "operand-made-by-an-operation-shows-its-zeros",
        program: "numeric digits 18\nd = 9999E8 + 0\n\
                  say d (999999999 * d) (999999999 * 999900000000)\n\
                  say (999999999 * -(9999E8)) (999999999 * 9999E8)\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "999900000000 9.998999990001E+20 9.99899999000100000E+20\n\
                        -9.998999990001E+20 9.998999990001E+20\n",
        crate_stdout: "999900000000 9.99899999000100000E+20 9.99899999000100000E+20\n\
                       -9.99899999000100000E+20 9.998999990001E+20\n",
    },
    LicensedDivergence {
        name: "lostdigits-counts-an-operation-result-as-shown",
        program: "signal on lostdigits\nnumeric digits 20\nv = '1E3' + 0\n\
                  numeric digits 3\nsay v (v + 0)\nexit\n\
                  lostdigits: say 'LOSTDIGITS' condition('D')\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "1000 1E+3\n",
        crate_stdout: "LOSTDIGITS 1000\n",
    },
    LicensedDivergence {
        name: "lostdigits-in-a-comparison-counts-an-operation-result-as-shown",
        program: "signal on lostdigits\nnumeric digits 20\nv = '1E3' + 0\n\
                  numeric digits 3\nsay v > 5\nexit\n\
                  lostdigits: say 'LOSTDIGITS' condition('D')\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "1\n",
        crate_stdout: "LOSTDIGITS 1000\n",
    },
    LicensedDivergence {
        name: "subclass-made-before-the-directives-sees-them",
        // `ASUB` is made in the metaclass `INIT` of `A`, before the `::METHOD`
        // directives of `A` are installed. The oracle's `ASUB` took the table
        // of `A` as it was then, so it has neither method and the send of `M1`
        // raises error 97.1, which the trap names by its code.
        program: "signal on syntax name trapped\no = .asub~new\n\
                  say o~hasMethod('M1') o~hasMethod('M2')\nsay o~m1 o~m2\nexit\n\
                  trapped: say 'trapped' condition('o')~code\n\
                  ::class Meta subclass class\n::method init\n\
                  \x20 forward class (super) continue\n\
                  \x20 if self~id = 'A' then .environment~asub = self~subclass('ASUB')\n\
                  ::class A metaclass Meta\n::method m1\n  return 'a1'\n\
                  ::method m2\n  return 'a2'\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "0 0\ntrapped 97.1\n",
        crate_stdout: "1 1\na1 a2\n",
    },
    LicensedDivergence {
        // `r[class.relation.oldest.deviation.33]`: of several entries at one
        // index or with one item, correxxt acts on and lists the oldest first.
        name: "relation-duplicates-oldest-first",
        program: "r = .relation~new\nr['k'] = 'v1'\nr['k'] = 'v2'\nr['j'] = 'v1'\n\
                  say r['k'] r~at('k') r~allAt('k')~makeString('L', ',') \
                  r~supplier('k')~item\n\
                  say r~index('v1') r~allIndex('v1')~makeString('L', ',')\n\
                  say r~removeItem('v1') r~allIndexes~makeString('L', ',') r~remove('k') \
                  r~allItems~makeString('L', ',')\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "v2 v2 v2,v1 v2\nj j,k\nv1 k,k v2 v1\n",
        crate_stdout: "v1 v1 v1,v2 v1\nk k,j\nv1 k,j v2 v1\n",
    },
    LicensedDivergence {
        // The line typed at the stop is `interpret 'x = 1'`: the oracle stops
        // once more after the clause of the string, so it reads one line more
        // than this crate does (Deviation 150).
        name: "typed-interpret-takes-a-stop-of-its-own",
        program: ".traceoutput~destination(.quiet~new)\n\
                  .debuginput~destination(.in~new(\"interpret 'x = 1'\"))\n\
                  trace ?a\nnop\nnop\nnop\nsay 'reads' .in~count\nexit\n\
                  ::class quiet\n::method lineout\n  return 0\n\
                  ::class in\n::attribute count class\n::method init\n\
                  \x20 expose line\n  use arg line\n  .in~count = 0\n\
                  ::method linein\n  expose line\n  .in~count += 1\n\
                  \x20 if .in~count = 1 then return line\n  return ''\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "reads 5\n",
        crate_stdout: "reads 4\n",
    },
    LicensedDivergence {
        // The line typed at the stop is `interpret 'trace off'`: the oracle
        // ignores the instruction and goes on stopping (Deviation 181).
        name: "typed-interpret-trace-takes-effect",
        program: ".traceoutput~destination(.quiet~new)\n\
                  .debuginput~destination(.in~new(\"interpret 'trace off'\"))\n\
                  trace ?a\nnop\nnop\nnop\nsay 'reads' .in~count trace()\nexit\n\
                  ::class quiet\n::method lineout\n  return 0\n\
                  ::class in\n::attribute count class\n::method init\n\
                  \x20 expose line\n  use arg line\n  .in~count = 0\n\
                  ::method linein\n  expose line\n  .in~count += 1\n\
                  \x20 if .in~count = 1 then return line\n  return ''\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "reads 5 ?A\n",
        crate_stdout: "reads 1 O\n",
    },
    LicensedDivergence {
        // The line typed at the stop calls a routine: the oracle traces it
        // and stops after its clauses (Deviation 182).
        name: "typed-call-runs-untraced",
        program: ".traceoutput~destination(.quiet~new)\n\
                  .debuginput~destination(.in~new(\"call sub\"))\n\
                  trace ?a\nnop\nnop\nnop\nsay 'reads' .in~count trace()\nexit\n\
                  sub: procedure\n  nop\n  return\n\
                  ::class quiet\n::method lineout\n  return 0\n\
                  ::class in\n::attribute count class\n::method init\n\
                  \x20 expose line\n  use arg line\n  .in~count = 0\n\
                  ::method linein\n  expose line\n  .in~count += 1\n\
                  \x20 if .in~count = 1 then return line\n  return ''\n",
        exit_code: 0,
        stderr: "",
        oracle_stdout: "reads 7 ?A\n",
        crate_stdout: "reads 4 ?A\n",
    },
];

/// A directory of this run's own, because an unresolved Rexx name searches the
/// current directory for an external routine -- `support::oracle::Oracle::run`'s
/// own doc comment carries what running a synthesised program from a directory
/// of stale `.rex` files measured.
fn fresh_run_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("licensed-{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
    dir
}

/// Writes one row's program into a directory of its own and answers the path
/// both interpreters are given, canonical so that a raised condition's report
/// would name it identically on either side.
fn materialise(case: &LicensedDivergence) -> PathBuf {
    let file = fresh_run_dir(case.name).join("case.rex");
    fs::write(&file, case.program)
        .unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
    fs::canonicalize(&file).unwrap_or_else(|e| panic!("cannot resolve {}: {e}", file.display()))
}

/// Runs one row's program in process.
fn run_crate(path: &Path) -> Outcome {
    let text = fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let path_str = path
        .to_str()
        .unwrap_or_else(|| panic!("case path {} is not valid UTF-8", path.display()));
    run_program(
        path_str,
        text,
        Invocation::none().with_deadline(support::oracle::RUN_DEADLINE),
    )
}

/// Every descriptor of one crate-side run, against what the row records.
fn assert_crate_side(case: &LicensedDivergence, outcome: &Outcome) {
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        case.crate_stdout,
        "[{}] this crate's own stdout moved",
        case.name
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stderr),
        case.stderr,
        "[{}] this crate's stderr moved; a licensed divergence \
         that starts raising is no longer silent and is no longer this row",
        case.name
    );
    assert_eq!(
        wrapped_exit_code(outcome.exit_code),
        case.exit_code,
        "[{}] this crate's exit status moved",
        case.name
    );
}

/// Every descriptor of the oracle-side run, against what the row records.
fn assert_oracle_side(case: &LicensedDivergence, cpp: &CppOutcome) {
    assert!(
        !did_not_finish(cpp),
        "[{}] the oracle did not finish: {:?} -- a structural failure, not a \
         byte comparison, and never a licensed divergence",
        case.name,
        cpp.termination
    );
    assert_eq!(
        String::from_utf8_lossy(&cpp.stdout),
        case.oracle_stdout,
        "[{}] the oracle's own answer moved, so what this row licenses a \
         difference from is no longer what it says",
        case.name
    );
    assert_eq!(
        String::from_utf8_lossy(&cpp.stderr),
        case.stderr,
        "[{}] the oracle's stderr moved",
        case.name
    );
    assert_eq!(
        cpp.expect_exit_code(),
        case.exit_code,
        "[{}] the oracle's exit status moved",
        case.name
    );
}

/// Every [`LICENSED_DIVERGENCES`] row still says exactly what it claims: the
/// two crate engines agree with each other, and both differ from the oracle
/// in the recorded way and in no other.
#[test]
fn the_licensed_divergences_still_diverge_exactly_as_recorded() {
    assert!(
        !LICENSED_DIVERGENCES.is_empty(),
        "an empty table asserts nothing; delete the test with the last row"
    );
    let oracle = locate();
    for case in LICENSED_DIVERGENCES {
        let path = materialise(case);
        let crate_side = run_crate(&path);
        let cpp = oracle.run(&path);

        assert_crate_side(case, &crate_side);
        assert_oracle_side(case, &cpp);

        assert_ne!(
            case.oracle_stdout, case.crate_stdout,
            "[{}] the two answers recorded here are the same, so this row \
             records no divergence at all",
            case.name
        );
    }
    assert_eq!(
        oracle.invocations(),
        LICENSED_DIVERGENCES.len(),
        "every row must be measured by running the oracle on it"
    );
}

/// The Deviations table and this table name exactly the same divergences,
/// each licensed by an active Deviation.
#[test]
fn the_deviations_table_and_this_table_name_the_same_divergences() {
    let deviations = support::deviations::load(&support::deviations::repository());
    let mut claimed = BTreeSet::new();
    for (number, deviation) in &deviations {
        for name in &deviation.witnesses {
            assert!(
                deviation.active,
                "withdrawn Deviation {number} still claims the witness {name}"
            );
            claimed.insert(name.as_str());
        }
    }
    let witnessed: BTreeSet<&str> = LICENSED_DIVERGENCES.iter().map(|case| case.name).collect();
    assert_eq!(
        claimed,
        witnessed,
        "the witnesses column of {} and the rows in LICENSED_DIVERGENCES have drifted \
         apart. A name only on the left is a Deviation claiming a witness that does not \
         run; a name only on the right is a witness for a divergence nothing licenses.",
        support::deviations::TABLE
    );
}

/// Start each late trace-prompt example at its own input queue so an earlier
/// condition cannot terminate the oracle before the input is read.
#[test]
fn late_trace_pause_cases_run_independently() {
    let source = include_str!("../../../corpus/lang/debug_pause_halt_line.rex");
    let (main, routines) = source.split_once("\nexit\ninner:").unwrap();
    let oracle = locate();
    for (label, caller, expected, upstream) in [
        (
            "ri",
            "say 'ri returned'",
            "[read 1: trace off; call r]\nri caught 4\nri returned 3\n",
            "[read 1: trace off; call r]\nri caught 4\nri returned 3\n",
        ),
        (
            "rf",
            "call rf\n",
            "[read 1: raise halt]\nrf finally\nrf failed 4\n",
            "[read 1: raise halt]\nerror 4\nerror 4.1\nrf not done\nrf finally\n",
        ),
        (
            "mf",
            "say 'mf returned'",
            "[read 1: raise nomethod]\nmf finally\nmf returned mf trapped 97\n",
            "[read 1: raise nomethod]\nerror 97\nerror 97.5\nmf not done\nmf finally\nmf returned mf not trapped\n",
        ),
        (
            "rx",
            "say 'rx returned'",
            "[read 1: raise halt]\nrx finally\nrx returned rx trapped 41\n",
            "[read 1: raise halt]\nerror 4\nerror 4.1\nrx not done\nrx finally\nrx returned rx trapped 41\n",
        ),
        (
            "rn",
            "say 'rn returned'",
            "[read 1: raise halt]\nrn inner finally\nrn outer finally\nrn returned rn trapped 4\n",
            "[read 1: raise halt]\nerror 4\nerror 4.1\nrn not done\nrn inner finally\nrn outer finally\nrn returned rn not trapped\n",
        ),
    ] {
        let input = main
            .split("\n.debuginput~destination")
            .find(|part| part.contains(caller))
            .unwrap();
        let program = format!(
            ".traceoutput~destination(.sh~new)\n.debuginput~destination{input}\nexit\ninner:{routines}"
        );
        let path = fresh_run_dir(label).join("case.rex");
        fs::write(&path, program).unwrap();
        let ours = run_crate(&path);
        let theirs = oracle.run(&path);
        assert_eq!(ours.stdout, expected.as_bytes(), "{label}");
        assert_eq!(theirs.stdout, upstream.as_bytes(), "{label}");
        assert!(
            ours.stderr.is_empty() && theirs.stderr.is_empty(),
            "{label}"
        );
        assert_eq!(wrapped_exit_code(ours.exit_code), 0, "{label}");
        assert_eq!(theirs.expect_exit_code(), 0, "{label}");
    }
}

/// The same between-clause transfer as the post-FINALLY example of
/// r[instr.finally.deviation.209], with no protected block.
#[test]
fn a_pending_handler_attributes_halt_to_the_completed_clause() {
    let source = "call on notready name r\nsignal on syntax\nsignal on halt\n\n\
        x = linein('no-such-file.txt') || (1/0)\n\n\n\nexit\nsyntax:\n\
        say 'syntax' sigl rc\nexit\nhalt:\nsay 'halt' sigl condition('c')\nexit\n\
        ::routine r\nsay 'r'\nraise halt\n";
    let path = fresh_run_dir("pending-halt-sigl").join("case.rex");
    fs::write(&path, source).unwrap();
    let ours = run_crate(&path);
    let theirs = locate().run(&path);
    assert_eq!(ours.stdout, b"syntax 5 42\nr\nhalt 11 HALT\n");
    assert_eq!(theirs.stdout, b"syntax 5 42\nr\nhalt 12 HALT\n");
    assert!(ours.stderr.is_empty() && theirs.stderr.is_empty());
    assert_eq!(wrapped_exit_code(ours.exit_code), 0);
    assert_eq!(theirs.expect_exit_code(), 0);
}
