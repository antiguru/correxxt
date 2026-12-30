//! The pins on the `base/bif` extractor: conservation, absolute committed
//! literals, a real floor, and the ooTest revision they were measured at.

use correxxt_extract::bif::{DropReason, extract_bif};
use correxxt_extract::find_test_groups;
use correxxt_extract::keyword::count_assert_same;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The ooTest revision every absolute literal below was measured at. Named in
/// each failure message so a red count is diagnosable as a moved checkout rather than
/// as a regression in this repository.
const OOTEST_REVISION: &str = "r14453";

/// What a red absolute-literal test most likely means, appended to every such
/// failure.
fn provenance() -> String {
    format!(
        "\n\nThese literals were measured against ooTest {OOTEST_REVISION}. `ootest/` is a \
         git-ignored checkout, not checked-in test data, so the first thing to check is \
         `python3 scripts/test_preflight.py --standalone`: if `ootest` is not at {OOTEST_REVISION}, the corpus moved underneath this test \
         and the fix is to re-measure and re-commit these numbers, not to relax them. If the \
         revision still matches, this is a real change in what the extractor accepts."
    )
}

fn suite_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ootest/ooRexx/base/bif")
}

/// Every group's `(name, calls, rows, raises)`, in `find_test_groups` order.
fn measure() -> Vec<(String, usize, usize, usize)> {
    let mut out = Vec::new();
    for path in find_test_groups(&suite_root()) {
        let bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let source = String::from_utf8_lossy(&bytes);
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("group")
            .to_string();
        let extraction = extract_bif(&name, &source);
        out.push((
            name,
            count_assert_same(&source),
            extraction.rows.len(),
            extraction.raises.len(),
        ));
    }
    out
}

/// The absolute committed literals, measured at [`OOTEST_REVISION`]. Each row
/// is `(group, assertSame calls, value rows, raise rows)`.
const PER_GROUP: &[(&str, usize, usize, usize)] = &[
    ("ABBREV", 130, 109, 4),
    ("ABS", 49, 44, 5),
    ("ADDRESS", 2, 0, 0),
    ("ARG", 64, 0, 0),
    ("B2X", 41, 25, 16),
    ("BEEP", 7, 3, 0),
    ("BITAND", 101, 83, 18),
    ("BITOR", 124, 105, 19),
    ("BITXOR", 136, 111, 25),
    ("BuiltinArgumentErrors", 12, 0, 0),
    ("BuiltinSearchOrder", 6, 0, 0),
    ("C2D", 127, 69, 33),
    ("C2X", 34, 32, 1),
    ("CENTER", 97, 74, 22),
    ("CENTRE", 97, 74, 22),
    ("CHANGESTR", 8, 8, 0),
    ("CHARIN", 16, 3, 0),
    ("CHAROUT", 184, 1, 1),
    ("CHARS", 29, 0, 1),
    ("COMPARE", 132, 119, 12),
    ("CONDITION", 47, 0, 0),
    ("COPIES", 479, 447, 0),
    ("COUNTSTR", 4, 4, 0),
    ("D2C", 53, 51, 2),
    ("D2X", 60, 58, 2),
    ("DATATYPE", 9, 6, 0),
    ("DATE", 768, 720, 0),
    ("DELSTR", 87, 79, 0),
    ("DELWORD", 69, 65, 0),
    ("DIGITS", 20, 5, 0),
    ("DIRECTORY", 7, 3, 0),
    ("DefaultStreams", 2, 0, 0),
    ("ERRORTEXT", 156, 140, 0),
    ("FILESPEC", 86, 0, 0),
    ("FORM", 3, 2, 0),
    ("FORMAT", 721, 710, 10),
    ("FUZZ", 0, 0, 0),
    ("GC", 0, 0, 0),
    ("INSERT", 124, 80, 0),
    ("LASTPOS", 184, 184, 0),
    ("LEFT", 32, 32, 0),
    ("LENGTH", 32, 32, 0),
    ("LINEIN", 9, 0, 0),
    ("LINEOUT", 27, 0, 0),
    ("LINES", 59, 6, 0),
    ("LOWER", 5, 5, 0),
    ("MAX", 16, 16, 0),
    ("MIN", 12, 12, 0),
    ("OVERLAY", 62, 62, 0),
    ("POS", 70, 44, 0),
    ("QUALIFY", 35, 10, 0),
    ("QUEUED", 5, 1, 0),
    ("RANDOM", 3, 0, 0),
    ("REVERSE", 27, 26, 0),
    ("RIGHT", 36, 36, 0),
    ("RXQUEUE", 43, 6, 0),
    ("SETLOCAL", 10, 1, 0),
    ("SIGN", 36, 36, 0),
    ("SOURCELINE", 6, 0, 0),
    ("SPACE", 77, 69, 0),
    ("STREAM", 137, 32, 0),
    ("STRIP", 110, 83, 0),
    ("SUBSTR", 64, 64, 0),
    ("SUBWORD", 130, 122, 0),
    ("SYMBOL", 46, 46, 0),
    ("TIME", 262, 137, 0),
    ("TRANSLATE", 33, 27, 0),
    ("TRUNC", 39, 39, 0),
    ("UPPER", 5, 5, 0),
    ("VALUE", 69, 42, 0),
    ("VAR", 0, 0, 0),
    ("VERIFY", 86, 84, 0),
    ("WORD", 60, 56, 0),
    ("WORDINDEX", 59, 55, 0),
    ("WORDLENGTH", 59, 55, 0),
    ("WORDPOS", 177, 177, 0),
    ("WORDS", 39, 39, 0),
    ("X2B", 49, 49, 0),
    ("X2C", 31, 31, 0),
    ("X2D", 66, 66, 0),
    ("XRANGE", 87, 52, 0),
];

/// Conservation, per group and in total. The property the whole extractor is
/// built around: every `self~assertSame` occurrence is either a row or is
/// accounted for by a named [`DropReason`], with nothing falling between.
#[test]
fn every_call_is_a_row_or_a_counted_drop() {
    for path in find_test_groups(&suite_root()) {
        let bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let source = String::from_utf8_lossy(&bytes);
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("group");
        let extraction = extract_bif(name, &source);
        let calls = count_assert_same(&source);
        assert_eq!(
            extraction.rows.len() + extraction.dropped(),
            calls,
            "{name}: {} rows + {} dropped != {calls} assertSame calls -- some occurrence is \
             neither extracted nor accounted for",
            extraction.rows.len(),
            extraction.dropped()
        );
    }
}

/// The absolute per-group literals, and the four totals.
#[test]
fn base_bif_yields_the_measured_counts() {
    let measured = measure();
    let committed: Vec<(String, usize, usize, usize)> = PER_GROUP
        .iter()
        .map(|&(name, calls, rows, raises)| (name.to_string(), calls, rows, raises))
        .collect();
    assert_eq!(
        measured,
        committed,
        "the per-group extraction no longer matches the committed table.{}",
        provenance()
    );

    let calls: usize = measured.iter().map(|r| r.1).sum();
    let rows: usize = measured.iter().map(|r| r.2).sum();
    let raises: usize = measured.iter().map(|r| r.3).sum();
    assert_eq!(
        (calls, rows, raises, calls - rows),
        (6485, 5069, 193, 1416),
        "the totals moved.{}",
        provenance()
    );
}

/// Every [`DropReason`]'s own count, including the ones standing at zero.
#[test]
fn the_drop_reasons_account_for_every_call_outside_the_population() {
    const EXPECTED: &[(DropReason, usize, usize)] = &[
        (DropReason::OutsideTestMethod, 6, 11),
        (DropReason::RoutineBody, 1, 5),
        (DropReason::InsideComment, 3, 25),
        (DropReason::ContinuedLine, 2, 2),
        (DropReason::NotAClause, 0, 0),
        (DropReason::UnparsedCallShape, 0, 0),
        (DropReason::ExpectedRaise, 193, 199),
        (DropReason::MessageSend, 117, 464),
        (DropReason::UnsupportedStatement, 134, 505),
        (DropReason::NumericNotConstant, 9, 14),
        (DropReason::UnresolvedFixture, 121, 121),
        (DropReason::InFileRoutine, 3, 8),
        (DropReason::NoValueUnderOptions, 12, 40),
        (DropReason::OtherExpectation, 0, 0),
        (DropReason::NonUtf8Source, 6, 11),
        (DropReason::SideEffectingAssertion, 1, 6),
        (DropReason::ClockDependent, 5, 5),
    ];
    assert_eq!(
        EXPECTED.len(),
        DropReason::ALL.len(),
        "a DropReason variant was added or removed without this table moving with it"
    );

    let mut measured: BTreeMap<DropReason, (usize, usize)> = BTreeMap::new();
    for reason in DropReason::ALL {
        measured.insert(*reason, (0, 0));
    }
    for path in find_test_groups(&suite_root()) {
        let bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let source = String::from_utf8_lossy(&bytes);
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("group");
        for blocked in extract_bif(name, &source).blocked {
            let entry = measured.entry(blocked.reason).or_default();
            entry.0 += 1;
            entry.1 += blocked.dropped;
        }
    }

    let committed: BTreeMap<DropReason, (usize, usize)> = EXPECTED
        .iter()
        .map(|&(reason, bodies, calls)| (reason, (bodies, calls)))
        .collect();
    assert_eq!(
        measured,
        committed,
        "the per-reason drop table moved.{}",
        provenance()
    );
    let dropped: usize = measured.values().map(|v| v.1).sum();
    assert_eq!(dropped, 1416, "the drop total moved.{}", provenance());
}

/// A real lower bound on the rows side, so that conservation cannot be
/// satisfied by an extractor that drops everything.
#[test]
fn the_row_floor() {
    const FLOOR: usize = 4000;
    let rows: usize = measure().iter().map(|r| r.2).sum();
    assert!(
        rows >= FLOOR,
        "only {rows} rows extracted, below the {FLOOR} floor -- conservation would still hold \
         with every call dropped, and this is what makes it mean something.{}",
        provenance()
    );
}

/// A `self~expectSyntax` suppresses every `assertSame` at or after it, and
/// **only** those.
#[test]
fn expect_syntax_suppresses_only_what_follows_it() {
    let after =
        "::method 'test_after'\n   self~expectSyntax(40.5)\n   self~assertSame(C2D(,-1), '-1')\n";
    let extraction = extract_bif("SYNTHETIC", after);
    assert!(
        extraction.rows.is_empty(),
        "an assertSame after an expectSyntax became a value row, which states a return value \
         where the body requires a raise: {:?}",
        extraction.rows
    );
    assert_eq!(extraction.raises.len(), 1);
    assert_eq!(extraction.raises[0].expect.major, 40);
    assert_eq!(extraction.raises[0].expect.sub, 5);
    assert_eq!(
        extraction.raises[0].operands,
        vec!["C2D(,-1)".to_string(), "'-1'".to_string()],
        "a raise row must carry both arguments in evaluation order -- base/bif writes the raiser \
         in either position"
    );
    assert_eq!(
        extraction.dropped(),
        1,
        "the suppressed call must still be counted"
    );

    // The adjacent success: the same two clauses the other way round is an
    // ordinary value row, and the expectation applies to nothing.
    let before = "::method 'test_before'\n   self~assertSame(1, 1)\n   self~expectSyntax(40.5)\n";
    let extraction = extract_bif("SYNTHETIC", before);
    assert_eq!(extraction.rows.len(), 1);
    assert!(extraction.raises.is_empty());
    assert_eq!(extraction.dropped(), 0);
}

/// A body is segmented at the next `::` directive of any kind, not at the next
/// `::method`.
#[test]
fn a_routine_after_a_method_is_not_part_of_it() {
    let source = "::method 'test_short'\n   self~assertSame(1, 1)\n\n\
                  ::routine handler\n   self~assertSame(2, 2)\n";
    let extraction = extract_bif("SYNTHETIC", source);
    assert_eq!(extraction.rows.len(), 1, "{:?}", extraction.rows);
    assert_eq!(
        extraction
            .blocked
            .iter()
            .filter(|b| b.reason == DropReason::RoutineBody)
            .map(|b| b.dropped)
            .sum::<usize>(),
        1,
        "the ::routine's own assertion was not attributed to the routine"
    );
}

/// Under `::options novalue` an unassigned symbol raises, so a row reading one
/// is dropped; without it the same row resolves.
#[test]
fn options_novalue_inverts_whether_an_unassigned_symbol_is_resolvable() {
    const BODY: &str = "::method 'test_nv'\n   self~assertSame('NV', nv)\n";
    let open = extract_bif("SYNTHETIC", BODY);
    assert_eq!(open.rows.len(), 1, "{:?}", open.blocked);

    for directive in ["::options novalue error", "::options all syntax"] {
        let source = format!("{directive}\n{BODY}");
        let closed = extract_bif("SYNTHETIC", &source);
        assert!(
            closed.rows.is_empty(),
            "{directive}: the symbol-equals-own-name resolution was applied in a file where \
             reading an unassigned symbol raises: {:?}",
            closed.rows
        );
        assert_eq!(
            closed
                .blocked
                .iter()
                .filter(|b| b.reason == DropReason::NoValueUnderOptions)
                .map(|b| b.dropped)
                .sum::<usize>(),
            1
        );
    }
}

/// The symbol after `~` or `~~` is a message name, not a variable, so it is
/// never an unassigned read under `::options novalue` and never a call to one
/// of the file's routines. The receiver is still read as a variable.
#[test]
fn a_message_name_is_not_a_variable_read() {
    for (expected, operand) in [
        ("1", ".array~of(.stringy~new)~items"),
        ("3", "'abc' ~ length"),
        ("1", ".array~new~~append(1)~items"),
    ] {
        let source = format!(
            "::options novalue error\n::method 'test_send'\n   \
             self~assertSame({expected}, {operand})\n::class stringy\n"
        );
        let extraction = extract_bif("SYNTHETIC", &source);
        assert_eq!(
            extraction.rows.len(),
            1,
            "{operand}: a message name was read as an unassigned variable: {:?}",
            extraction.blocked
        );
    }

    let routine = "::method 'test_send'\n   self~assertSame(1, .array~new~append(1))\n\
                   ::routine append\n   return 0\n";
    let extraction = extract_bif("SYNTHETIC", routine);
    assert_eq!(
        extraction.rows.len(),
        1,
        "a message named like a file routine was taken for a call to it: {:?}",
        extraction.blocked
    );

    // The adjacent drop: an unassigned receiver is still a variable read.
    let receiver =
        "::options novalue error\n::method 'test_send'\n   self~assertSame(3, nv~length)\n";
    let extraction = extract_bif("SYNTHETIC", receiver);
    assert!(extraction.rows.is_empty(), "{:?}", extraction.rows);
    assert_eq!(
        extraction
            .blocked
            .iter()
            .filter(|b| b.reason == DropReason::NoValueUnderOptions)
            .map(|b| b.dropped)
            .sum::<usize>(),
        1
    );
}

/// A message named like a builtin whose call is special-cased -- `random`,
/// `date`, `time`, `value` -- is a send to the receiver, not a call of the
/// builtin, so it is neither a clock read nor a variable assignment.
#[test]
fn a_message_named_like_a_special_builtin_is_not_the_builtin() {
    for operand in [
        ".stringy~new~random(5)",
        ".stringy~new~date",
        ".stringy~new~date('S')",
        ".stringy~new~time('L')",
        ".stringy~new ~~ time('L')",
    ] {
        let source =
            format!("::method 'test_send'\n   self~assertSame(1, {operand})\n::class stringy\n");
        let extraction = extract_bif("SYNTHETIC", &source);
        assert_eq!(
            extraction.rows.len(),
            1,
            "{operand}: a message was taken for a clock read: {:?}",
            extraction.blocked
        );
    }

    // The setter form of `VALUE` blocks what follows it; a message named
    // `value` with two arguments assigns nothing and blocks nothing.
    let source = "::method 'test_value'\n   self~assertSame(1, .stringy~new~value(n,'abc'))\n   \
                  self~assertSame(1, n)\n::class stringy\n";
    let extraction = extract_bif("SYNTHETIC", source);
    assert_eq!(extraction.rows.len(), 2, "{:?}", extraction.blocked);

    // The adjacent drop: the same names as plain calls are still special.
    let call = "::method 'test_call'\n   self~assertSame(1, random(5))\n";
    assert!(extract_bif("SYNTHETIC", call).rows.is_empty());
}

/// A block comment between `~` and the message name does not make the name a
/// variable read: it is still a message, and the words inside the comment are
/// not symbols at all.
#[test]
fn a_comment_between_the_tilde_and_the_message_name_is_skipped() {
    for operand in [
        ".stringy~/* c */new~items",
        ".stringy~ /* a /* nested */ b */ new~items",
        ".stringy~/* one */ /* two */new~items",
    ] {
        let source = format!(
            "::options novalue error\n::method 'test_send'\n   \
             self~assertSame(0, {operand})\n::class stringy\n"
        );
        let extraction = extract_bif("SYNTHETIC", &source);
        assert_eq!(
            extraction.rows.len(),
            1,
            "{operand}: a commented message send was dropped: {:?}",
            extraction.blocked
        );
    }

    // The adjacent drop: a comment word is not what keeps an unassigned
    // receiver from being a read.
    let receiver = "::options novalue error\n::method 'test_send'\n   \
                    self~assertSame(3, nv~/* c */length)\n";
    let extraction = extract_bif("SYNTHETIC", receiver);
    assert!(extraction.rows.is_empty(), "{:?}", extraction.rows);
}

/// A `.local` fixture is substituted stem-aware, and a name the file sets twice
/// is not substituted at all.
#[test]
fn a_local_fixture_is_substituted_and_an_ambiguous_one_is_not() {
    let source = "::method 'test000'\n   .local~v8 = 'one two three four'\n\n\
                  ::method 'test_read'\n   v8. = .v8\n   self~assertSame('four', word((v8.10),4))\n";
    let extraction = extract_bif("SYNTHETIC", source);
    assert_eq!(extraction.rows.len(), 1, "{:?}", extraction.blocked);
    assert_eq!(
        extraction.rows[0].prelude,
        vec!["v8. = ('one two three four')".to_string()],
        "the fixture was not substituted, so the row asserts something about the literal text \
         `.V8` rather than about the value the file set"
    );

    // The other direction: a second, different assignment to the same name makes
    // which value is in force depend on the order the framework ran the bodies
    // in, so the row is dropped rather than resolved to a guess.
    let ambiguous = source.replace(
        "::method 'test_read'",
        "::method 'test001'\n   .local~v8 = 'something else'\n\n::method 'test_read'",
    );
    let extraction = extract_bif("SYNTHETIC", &ambiguous);
    assert!(extraction.rows.is_empty(), "{:?}", extraction.rows);
    assert_eq!(
        extraction
            .blocked
            .iter()
            .filter(|b| b.reason == DropReason::UnresolvedFixture)
            .map(|b| b.dropped)
            .sum::<usize>(),
        1
    );
}

/// An `assertSame` whose own arguments assign through `VALUE` invalidates the
/// rows behind it, and not the row it is part of.
#[test]
fn a_value_setter_blocks_the_assertions_behind_it() {
    let source = "::method 'test_setter'\n   v = 17\n   n = 'v'\n   \
                  self~assertSame(17, value(n,'abc'))\n   self~assertSame('abc', value(n))\n";
    let extraction = extract_bif("SYNTHETIC", source);
    assert_eq!(extraction.rows.len(), 1, "{:?}", extraction.rows);
    assert_eq!(extraction.rows[0].expected, "value(n,'abc')");
    assert_eq!(
        extraction
            .blocked
            .iter()
            .filter(|b| b.reason == DropReason::SideEffectingAssertion)
            .map(|b| b.dropped)
            .sum::<usize>(),
        1
    );

    // The adjacent success: the reader form assigns nothing and blocks nothing.
    let reader = source.replace("value(n,'abc')", "value(n)");
    assert_eq!(extract_bif("SYNTHETIC", &reader).rows.len(), 2);
}

/// A `DATE`/`TIME` call with an input value is deterministic and a bare one is
/// not, and only the second is dropped.
#[test]
fn a_clock_read_is_dropped_and_a_reformat_is_not() {
    let bare = "::method 'test_clock'\n   self~assertSame(8, length(date('S')))\n";
    let extraction = extract_bif("SYNTHETIC", bare);
    assert!(extraction.rows.is_empty(), "{:?}", extraction.rows);
    assert_eq!(
        extraction
            .blocked
            .iter()
            .filter(|b| b.reason == DropReason::ClockDependent)
            .map(|b| b.dropped)
            .sum::<usize>(),
        1
    );

    let supplied =
        "::method 'test_reformat'\n   self~assertSame('19961113', date('S','1996-11-13','I'))\n";
    assert_eq!(extract_bif("SYNTHETIC", supplied).rows.len(), 1);

    // An omitted second argument is a clock read too, which a "counts its
    // arguments" rule alone would wave through.
    let omitted = "::method 'test_omitted'\n   self~assertSame(8, length(date('S',,'I')))\n";
    assert!(extract_bif("SYNTHETIC", omitted).rows.is_empty());
}
