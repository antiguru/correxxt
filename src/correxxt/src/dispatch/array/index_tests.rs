//! Array indexes that run methods while they are read, and sizes near the limits.

use super::{MAX_FIXED_ARRAY_SIZE, array_sizes};
use crate::error::Failure;
use crate::{Invocation, run_program_collect_every_alloc};

/// What `source` prints, followed by a routine `try` that runs its argument and answers `r` or
/// the code of an error, and by the class `turn`, whose instances run `code` when they are read
/// as the index `value`. Every allocation collects, so an object that nothing holds is gone.
fn output(source: &str) -> String {
    let source = format!(
        "{source}\n\
         ::routine try\n\
         use arg code, a\n\
         signal on syntax name bad\n\
         r = 'done'; interpret code; return r\n\
         bad: return condition('o')~code\n\
         ::class turn\n\
         ::method init\n\
         expose value code a; use arg value, code, a\n\
         ::method makeString\n\
         expose value code a; interpret code\n\
         return value\n"
    );
    let outcome =
        run_program_collect_every_alloc("/t.rex", source.into_bytes(), Invocation::none());
    let errors = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{errors}");
    String::from_utf8(outcome.stdout).expect("ASCII output")
}

#[test]
fn an_index_that_changes_the_array_is_put_into_the_array_as_it_is_then() {
    // One dimension: the array shrinks, grows, or gets two dimensions while the index is read.
    let source = "a = .array~of(1, 2, 3)\n\
         a[.turn~new(3, 'a~delete(1); a~delete(1)', a)] = 'x'\n\
         say a~size a~items a[3]\n\
         a[.turn~new(2, 'a[9] = 1', a)] = 'y'\n\
         say a~size a[2] a[9]\n\
         a = .array~new\n\
         say try(\"a[.turn~new(2, 'a[2, 2] = 1', a)] = 'z'\", a) a~dimensions~toString('l', ' ')\n";
    assert_eq!(output(source), "3 2 x\n9 y 1\n93.925 2 2\n");
    // Several dimensions.
    let source = "a = .array~new(2, 2); a[2, 2] = 'old'\n\
         a[1, .turn~new(3, 'a[5, 1] = \"new\"', a)] = 'x'\n\
         say a~dimensions~toString('l', ' ') a[2, 2] a[5, 1] a[1, 3] a~items\n\
         a = .array~new\n\
         say try(\"a[1, .turn~new(3, 'a[4] = 1', a)] = 'z'\", a) a~size\n\
         a = .array~new(2, 2)\n\
         say a[1, .turn~new(2, 'a[5, 5] = 1', a)]~isNil a~size\n";
    assert_eq!(output(source), "5 3 old new x 3\n93.926 4\n1 25\n");
}

#[test]
fn a_read_past_the_end_after_the_index_shrank_the_array_finds_nothing() {
    let source = "a = .array~of(1, 2, 3)\n\
         say a[.turn~new(3, 'a~delete(1)', a)]~isNil\n\
         a = .array~of(1, 2, 3)\n\
         say a~hasIndex(.turn~new(3, 'a~delete(1)', a))\n\
         a = .array~of(1, 2, 3)\n\
         say a~remove(.turn~new(3, 'a~delete(1)', a))~isNil a~size\n";
    assert_eq!(output(source), "1\n0\n1 2\n");
}

#[test]
fn the_items_of_a_list_stay_while_an_index_empties_it() {
    let source = "a = .array~new(3, 3); a[2, 3] = 'found'\n\
         list = .array~new\n\
         list[1] = .turn~new(2, 'a~empty', list)\n\
         list[2] = .turn~new(3, '', list)\n\
         say a[list] list~items\n\
         list[1] = .turn~new(2, 'a~empty', list)\n\
         list[2] = .turn~new(3, '', list)\n\
         say .array~new(list)~dimensions~toString('l', ' ') list~items\n";
    assert_eq!(output(source), "found 0\n2 3 0\n");
}

#[test]
fn a_put_that_fails_changes_nothing() {
    let source = "a = .array~new(2, 2); a[1, 2] = 'x'\n\
         say try('a[3, 0] = 1', a) try('a[3, 100000000000000000] = 1', a),\n\
         try('a[3, 999999999999999999] = 1', a) a~dimensions~toString('l', ' ') a~items\n\
         b = .array~of(1)\n\
         say try('a[100000000000000001] = 1', b) try('a[100000000000000000] = 1', b) b~size\n\
         c = .array~new\n\
         say try('a[2, 0] = 1', c) try('a[2, 99999999999999999] = 1', c) c~dimension\n";
    assert_eq!(
        output(source),
        "93.924 93.959 93.959 2 2 1\n93.959 5.0 1\n93.924 93.959 0\n"
    );
}

#[test]
fn a_dimension_of_no_size_grows_like_any_other() {
    let source = "a = .array~new(0, 3); a[2, 1] = 'x'\n\
         say a~dimensions~toString('l', ' ') a[2, 1] a~size\n\
         a = .array~new(0); say a~at(1)~isNil try('r = a[1, 1]', a); a[2] = 'y'\n\
         say a~dimension a~dimension(1) a~dimension(2) a~size\n\
         a = .array~new; say a~dimension(1) a~dimension; a[1, 1] = 2; say a~dimension(2) a~dimension(3)\n";
    assert_eq!(output(source), "2 3 x 6\n1 93.926\n1 2 0 2\n0 0\n1 0\n");
}

#[test]
fn an_array_from_an_empty_list_has_no_dimension_for_good() {
    let source = "do code over .array~of('r = a[1]', 'a[1] = 5', 'a[1, 1] = 5', 'r = a~at(1, 1)',,\n\
         'r = a~hasIndex(1)', 'r = a~remove(1)', 'r = a~next(1)', 'r = a~previous(1)',,\n\
         'r = a[]', 'r = a~at', 'r = a~hasIndex()', 'r = a~remove', 'a[] = 3', 'a~put(3)')\n\
         a = .array~new(.array~new)\n\
         call charout , try(code, a) a~dimension a~dimension(1) a~size a~items || '/'\n\
         end\n";
    let unchanged = |answer: &str| format!("{answer} 0 0 1 0/");
    let expected = [
        unchanged("93.926").repeat(8),
        unchanged("The NIL object").repeat(2),
        unchanged("0"),
        unchanged("The NIL object"),
        unchanged("93.901").repeat(2),
    ];
    assert_eq!(output(source), expected.concat());
}

#[test]
fn an_index_list_without_items_names_the_slot_of_an_array_without_dimensions() {
    let source = "a = .array~new(.array~new)\n\
         none = .array~new\n\
         say a~at(none)\n\
         a~put(3, none)\n\
         say a~items a~size a~dimension a[] a~at a~at(none)\n\
         say try('a[] = 4', a) try('a~put(4)', a) try('a[1] = 4', a) a[]\n\
         a[none] = 5\n\
         say a~remove a~items a~size a~dimension a[]\n\
         a~put(6, none)\n\
         say a~remove(none) a~items\n\
         say try('a~put(3, .array~new)', .array~new) try('a~put(3, .array~new)', .array~of(1))\n";
    let expected = "The NIL object\n\
         1 1 0 3 3 3\n\
         93.901 93.901 93.926 3\n\
         5 0 1 0 The NIL object\n\
         6 0\n\
         93.901 93.901\n";
    assert_eq!(output(source), expected);
}

#[test]
fn an_omitted_index_of_a_put_is_named_by_its_place() {
    let source = "do new over .array~of('.array~new', '.array~new(2, 2)', '.array~new(2, 2, 2)')\n\
         call charout , named(new, 'a~put(5, , 1)') named(new, 'a[, 1] = 5')\n\
         call charout , ' ' || named(new, 'a~put(5, , 1, 1)') named(new, 'a~put(5, 1, , 1)')\n\
         say ' ' || named(new, 'a[1, , 1] = 5')\n\
         end\n\
         exit\n\
         named: procedure\n\
         use arg new, code\n\
         signal on syntax name bad\n\
         interpret 'a =' new; interpret code; return 'done'\n\
         bad: c = condition('o'); return c~code'/'c~additional[1]\n";
    let expected = "93.903/1 93.903/1 93.903/1 93.903/2 93.903/2\n\
         93.903/3 93.903/3 93.926/2 93.926/2 93.926/2\n\
         93.925/3 93.925/3 93.903/3 93.903/4 93.903/4\n";
    assert_eq!(output(source), expected);
}

#[test]
fn an_array_from_a_list_with_one_size_keeps_its_one_dimension() {
    let source = "do new over .array~of('.array~new(.array~of(1))', '.array~new(.array~of(0))',,\n\
         '.array~new(0)', '.array~new(1)')\n\
         interpret 'a =' new\n\
         call charout , a~dimension a~size a~dimension(1) || '; '\n\
         a[2] = 'x'; a~delete(1); a~delete(1)\n\
         call charout , a~dimension a~size a~dimension(1) || '; '\n\
         r = try('a[2, 2] = 5', a)\n\
         say r a~dimension a~size\n\
         end\n\
         a = .array~new(.array~of(2))\n\
         a[1] = 'p'; a~append('q'); a[5] = 'r'\n\
         say a~size a~items a~dimension a~dimensions~makeString('L', 'x') a~dimension(1)\n";
    let expected = "1 1 1; 1 0 0; 93.926 1 0\n\
         1 0 0; 1 0 0; 93.926 1 0\n\
         1 0 0; 1 0 0; 93.926 1 0\n\
         1 1 1; 0 0 0; done 2 4\n\
         5 3 1 5 5\n";
    assert_eq!(output(source), expected);
}

#[test]
fn sizes_multiply_up_to_the_limit_of_the_language() {
    let code = |sizes: &[u64]| match array_sizes(sizes) {
        Ok((_, count)) => Ok(count),
        Err(Failure::Raised(raised)) => Err((raised.number, raised.sub)),
        Err(other) => panic!("{other:?}"),
    };
    assert_eq!(code(&[2, 3, 4]), Ok(24));
    assert_eq!(code(&[2, 0, 4]), Ok(0));
    assert_eq!(code(&[MAX_FIXED_ARRAY_SIZE + 1]), Err((93, 959)));
    assert_eq!(code(&[MAX_FIXED_ARRAY_SIZE, 2]), Err((93, 959)));
    assert_eq!(code(&[u64::MAX, u64::MAX]), Err((93, 959)));
    // Only products are bounded: a size past the limit after a size of 0 makes an array of no
    // slots. A product of the sizes so far may pass the limit by one, and the product of all of
    // them may not.
    let one_past = [
        code(&[MAX_FIXED_ARRAY_SIZE + 1, 0]),
        code(&[MAX_FIXED_ARRAY_SIZE + 1, 1, 0]),
    ];
    assert_eq!(code(&[MAX_FIXED_ARRAY_SIZE + 2, 0]), Err((93, 959)));
    assert_eq!(code(&[MAX_FIXED_ARRAY_SIZE / 2 + 1, 2, 0]), Err((93, 959)));
    assert_eq!(code(&[MAX_FIXED_ARRAY_SIZE + 1, 1]), Err((93, 959)));
    assert_eq!(code(&[1, MAX_FIXED_ARRAY_SIZE + 1]), Err((93, 959)));
    let none = code(&[0, MAX_FIXED_ARRAY_SIZE + 1]);
    let most = code(&[MAX_FIXED_ARRAY_SIZE / 5, 5]);
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(none, Ok(0));
        assert_eq!(one_past, [Ok(0), Ok(0)]);
        assert_eq!(most, Ok(100_000_000_000_000_000));
    }
    #[cfg(target_pointer_width = "32")]
    {
        assert_eq!(none, Err((5, 0)));
        assert_eq!(one_past, [Err((5, 0)), Err((5, 0))]);
        assert_eq!(most, Err((5, 0)));
    }
}

/// `new` bounds the product of its sizes, not each size: after a size of 0, a size past the
/// limit makes an array of no slots with that dimension, as ooRexx makes it. A first size one
/// past the limit is let through before a size of 0, as on ooRexx, and one two past it is not,
/// and is raised before a later size that is not a size.
#[cfg(target_pointer_width = "64")]
#[test]
fn a_size_past_the_limit_after_a_size_of_0_makes_an_empty_array() {
    let source = "big = 288230376151711744\n\
         a = .array~new(0, big)\n\
         say a~dimension a~size a~items a~dimension(2)\n\
         say .array~new(2, 0, big)~dimensions~makeString('L', 'x')\n\
         say try('r = .array~new(288230376151711744, 0)') try('r = .array~new(1, 288230376151711744)')\n\
         say .array~new(100000000000000001, 0)~dimensions~makeString('L', 'x')\n\
         say try('r = .array~new(100000000000000002, 0)') try('r = .array~new(100000000000000001, 1)')\n\
         say try('r = .array~new(100000000000000002, 0, 1000000000000000000)'),\n\
           try('r = .array~new(.array~of(100000000000000002, 0, -1))'),\n\
           try('r = .array~new(0, 100000000000000002, 1000000000000000000)')";
    assert_eq!(
        output(source),
        "2 0 0 288230376151711744\n2x0x288230376151711744\n93.959 93.959\n\
         100000000000000001x0\n93.959 93.959\n93.959 93.959 93.906\n"
    );
}

/// An array made from an empty list of sizes has one slot, no dimension and an empty list as its
/// only index (`class.array.new.no-sizes`).
#[test]
fn an_array_without_a_dimension_stays_one() {
    let source = "a = .array~new(.array~new); a[.array~new] = 'x'\n\
         do code over 'a~append(1)', 'a~insert(1)', 'a~insert(1, 1)', 'a~delete(1)', \
             'a~delete(.array~new)', 'a~section(1)', 'a[1] = 1', 'r = a[1]'\n\
           call charout , try(code, a)' '\n\
         end\n\
         say a~size a~dimension a~items a~dimensions~items\n\
         say a~first~items a~last~items a~index('x')~items a~allIndexes[1]~items \
             a~supplier~index~items a[a~first]\n\
         b = .sub~new(.array~new)\n\
         say try('b = .sub~new(.array~new); b~append(1)', b) b~size b~dimension\n\
         ::class sub subclass array\n";
    assert_eq!(
        output(source),
        "93.954 93.954 93.954 93.954 93.954 93.954 93.926 93.926 1 0 1 0\n\
         0 0 0 0 0 x\n93.954 1 0\n"
    );
}

/// The messages on an array made from no sizes (`class.array.new.no-sizes`) that change its form
/// or answer an index, where it is empty, holds an item, and is emptied again.
#[test]
fn an_array_without_a_dimension_answers_as_one_when_it_is_copied_or_emptied() {
    let source = "a = .array~new(.array~new); call show a\n\
         a~fill('f'); call show a\n\
         b = a~copy; a~empty; call show a; call show b\n\
         call show .sub~new(.array~new)~~fill('f')\n\
         say try('r = a~union(.array~of(1))', a) try('r = a~union(.array~of(1))', b)\n\
         exit\n\
         show: procedure; use arg a\n\
         do code over 'a~append(1)', 'a~insert(1, .nil)', 'a~delete(1)', 'a~section(1, 1)'\n\
           call charout , try(code, a)' '\n\
         end\n\
         say a~size a~dimension a~items a~dimensions~items a~allIndexes~items\n\
         do index over a~first, a~last, a~index('f')\n\
           if index~isNil then call charout , 'none '\n\
           else call charout , index~class~id index~size index~dimension a[index]' '\n\
         end\n\
         say; return\n\
         ::class sub subclass array\n";
    let refused = "93.954 ".repeat(4);
    let empty = format!("{refused}1 0 0 0 0\nnone none none \n");
    let full = format!("{refused}1 0 1 0 1\n{}\n", "Array 0 0 f ".repeat(3));
    let expected = format!("{empty}{full}{empty}{full}{full}93.954 93.954\n");
    assert_eq!(output(source), expected);
}
