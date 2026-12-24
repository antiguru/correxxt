//! SysStemDelete, SysStemInsert, SysStemCopy and SysStemSort: what a program sees where a count is
//! far larger than the stem, where an item's own methods run, and how items are compared.

use super::{Columns, SortKey};

/// What `source` prints. It runs normally and collecting at every allocation, which have to agree,
/// so that a value that the function doesn't hold shows.
fn output(source: &str) -> String {
    let source = source.as_bytes().to_vec();
    let normal = crate::run_program("/t.rex", source.clone(), crate::Invocation::none());
    let stressed =
        crate::run_program_collect_every_alloc("/t.rex", source, crate::Invocation::none());
    assert_eq!(String::from_utf8_lossy(&normal.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&normal.stdout),
        String::from_utf8_lossy(&stressed.stdout)
    );
    String::from_utf8(normal.stdout).unwrap()
}

/// SysStemDelete drops a range of 10\*\*18 items by the tails that are there, and leaves the tails
/// that only look like an item's number.
#[test]
fn a_delete_of_more_items_than_there_are_ends() {
    let printed = output(
        "s.0 = 999999999999999999; s.1 = 'a'; s.2 = 'b'; s.70000 = 'c'; s.999999999999999999 = 'd'\n\
         t = '01'; s.t = 'e'; t = '+2'; s.t = 'f'; t = ' 2'; s.t = 'g'; s.x = 'h'; s.2.5 = 'i'; s.1e0 = 'j'\n\
         t = -3; s.t = 'k'\n\
         say SysStemDelete('s.', 2, 999999999999999998) s.0\n\
         say s.~allIndexes~sort~makeString('L', ',')\n\
         call q\n\
         exit\n\
         q: procedure expose s.0 s.1 s.7\n\
         s.0 = 5000; s.1 = 'a'; s.7 = 'b'; s.5000 = 'c'\n\
         say SysStemDelete('s.', 1, 5000) s.0 symbol('s.1') symbol('s.7') symbol('s.5000')\n",
    );
    assert_eq!(printed, "0 1\n 2,+2,-3,0,01,1,1E0,2.5,X\n0 0 LIT LIT LIT\n");
}

/// The last items of a range at the limit between the two ways to drop it.
#[test]
fn a_delete_drops_every_item_past_the_new_count() {
    for removed in [4095, 4096, 4097, 4098] {
        let printed = output(&format!(
            "do i = 0 to 5000; s.i = i; end\n\
             s.0 = 4999\n\
             say SysStemDelete('s.', 101, {removed}) s.0 s.101 s.~items\n\
             n = s.0 + 1; say symbol('s.n') symbol('s.4999') s.5000\n"
        ));
        let left = 4999 - removed;
        // The count, the items and the tail past the old count.
        assert_eq!(
            printed,
            format!("0 {left} {} {}\nLIT LIT 5000\n", 101 + removed, left + 2)
        );
    }
}

/// The string of each item is the item afterwards, and is held while the methods of the items
/// after it run, which here take everything out of the stem.
#[test]
fn a_sort_keeps_its_strings_while_an_item_empties_the_stem() {
    let printed = output(
        "s.0 = 4; s.1 = .k~new(s., 'delta delta delta'); s.2 = 'alpha alpha alpha'\n\
         s.3 = .stem~new('charlie charlie charlie'); s.4 = .k~new(s., 'bravo bravo bravo')\n\
         say SysStemSort('s.')\n\
         do i = 1 to 4; say s.i~class~id s.i; end\n\
         ::class k\n\
         ::method init\n\
           expose t. v\n\
           use arg t., v\n\
         ::method string\n\
           expose t. v\n\
           if v~left(1) = 'b' then t.~empty\n\
           x = copies('filler ', 50)\n\
           return v~copies(1)\n",
    );
    assert_eq!(
        printed,
        "0\n\
         String alpha alpha alpha\n\
         String bravo bravo bravo\n\
         String charlie charlie charlie\n\
         String delta delta delta\n"
    );
}

/// A sort becomes independent of an object whose string can change later.
#[test]
fn a_sorted_buffer_becomes_a_string_of_its_own() {
    let printed = output(
        "b = .mutablebuffer~new('bravo bravo bravo')\n\
         s.0 = 2; s.1 = b; s.2 = 'alpha'\n\
         call SysStemSort 's.'\n\
         b~append(' more')\n\
         say s.2~class~id s.2\n",
    );
    assert_eq!(printed, "String bravo bravo bravo\n");
}

/// The object that holds the count may take itself out of the stem while it is read.
#[test]
fn a_count_that_drops_itself_is_read() {
    for (call, left) in [
        ("SysStemSort('s.')", "0 S.0 alpha bravo"),
        ("SysStemDelete('s.', 1)", "0 1 alpha S.2"),
        ("SysStemInsert('s.', 3, 'x')", "0 3 bravo alpha"),
    ] {
        let printed = output(&format!(
            "s.1 = 'bravo'; s.2 = 'alpha'; s.0 = .k~new(s.)\n\
             say {call} s.0 s.1 s.2\n\
             ::class k\n\
             ::method init\n\
               expose t.\n\
               use arg t.\n\
             ::method string\n\
               expose t.\n\
               drop t.0\n\
               x = copies('filler ', 50)\n\
               return ' 2.00000000000 '\n"
        ));
        assert_eq!(printed, format!("{left}\n"), "{call}");
    }
}

/// SysStemSort reads the items one by one from the first, each with its string: the string of an
/// item can give a later item its value, and comes too late for an earlier one.
#[test]
fn a_sort_reads_an_item_after_the_strings_of_the_ones_before_it() {
    for (object, unset, printed) in [(1, 2, "0 b a\n"), (2, 1, "40.924 1\n")] {
        let source = format!(
            "s.0 = 2; s.{object} = .k~new(s.); drop s.{unset}\n\
             signal on syntax\n\
             say SysStemSort('s.') s.2 s.1\n\
             exit\n\
             syntax: say condition('o')~code condition('o')~additional[1]\n\
             ::class k\n\
             ::method init\n\
               expose t.\n\
               use arg t.\n\
             ::method string\n\
               expose t.\n\
               t.{unset} = 'a'\n\
               return 'b'\n"
        );
        assert_eq!(output(&source), printed, "item {unset} has no value");
    }
}

/// SysStemSort reads all items before it writes one, and SysStemCopy with a count that is
/// omitted, `I` and one stem for both reads the items where the move has put them.
#[test]
fn a_failed_sort_changes_nothing_and_a_copy_into_itself_reads_what_it_moved() {
    let printed = output(
        "s.0 = 3; s.1 = .array~of('b'); s.2 = 'a'\n\
         call fail\n\
         say s.1~class~id s.2 s.0\n\
         s.0 = 3; s.1 = 'a'; s.2 = 'b'; s.3 = 'c'\n\
         say SysStemCopy('s.', 's.', 2, 2, , 'I') s.0 s.1 s.2 s.3 s.4 s.5\n\
         exit\n\
         fail: signal on syntax\n\
         call SysStemSort 's.'\n\
         syntax: say condition('o')~code\n\
         return\n",
    );
    // Items 2 and 3 move to 4 and 5, and then item 2 goes to 2 and item 3 to 3.
    assert_eq!(printed, "40.924\nArray a 3\n0 5 a b c b c\n");
}

/// The position that a 40.924 names: SysStemDelete names the place that the missing item was to
/// move to, and SysStemInsert the missing item itself.
#[test]
fn a_missing_item_is_named_by_its_place_after_a_delete_and_by_its_own_in_an_insert() {
    for (call, missing, named) in [
        ("SysStemDelete('s.', 1, 2)", 3, 1),
        ("SysStemDelete('s.', 1, 2)", 6, 4),
        ("SysStemDelete('s.', 2, 1)", 3, 2),
        ("SysStemDelete('s.', 4, 2)", 6, 4),
        ("SysStemInsert('s.', 3, 'x')", 5, 5),
        ("SysStemInsert('s.', 1, 'x')", 1, 1),
        ("SysStemInsert('s.', 6, 'x')", 6, 6),
    ] {
        let printed = output(&format!(
            "do i = 0 to 6; s.i = i; end\n\
             s.0 = 6; drop s.{missing}\n\
             signal on syntax\n\
             say {call}\n\
             exit\n\
             syntax: say condition('o')~code condition('o')~additional~makeString('L', ' ')\n"
        ));
        assert_eq!(
            printed,
            format!("40.924 {named}\n"),
            "{call} without item {missing}"
        );
    }
}

/// The position that a 40.924 of SysStemCopy names counts the items to be copied from 0, wherever
/// they go. The count of the target is the new one by then with `I`, and the old one with `O`.
#[test]
fn a_missing_item_is_named_by_its_place_among_the_copied_ones() {
    for (from, to, count, missing, named) in [
        (1, 1, 4, 3, 2),
        (1, 1, 4, 1, 0),
        (3, 1, 4, 3, 0),
        (3, 1, 4, 6, 3),
        (4, 2, 3, 5, 1),
        (4, 7, 3, 5, 1),
    ] {
        for (option, size) in [('O', 6), ('I', 6 + count)] {
            let printed = output(&format!(
                "do i = 0 to 6; s.i = i; t.i = -i; end\n\
                 s.0 = 6; t.0 = 6; drop s.{missing}\n\
                 signal on syntax\n\
                 say SysStemCopy('s.', 't.', {from}, {to}, {count}, '{option}')\n\
                 exit\n\
                 syntax: say condition('o')~code condition('o')~additional~makeString('L', ' ') t.0\n"
            ));
            assert_eq!(
                printed,
                format!("40.924 {named} {size}\n"),
                "{count} from {from} to {to} with {option}, without item {missing}"
            );
        }
    }
}

/// The key of `item`, with its bytes in place of where they are.
fn key(first: usize, last: Option<usize>, caseless: bool, item: &str) -> SortKey<Vec<u8>> {
    let columns = Columns {
        first,
        last,
        caseless,
    };
    // What earlier items left there is not part of the key.
    let mut bytes = b"before".to_vec();
    match columns.key(item.as_bytes(), &mut bytes) {
        SortKey::Short(length) => SortKey::Short(length),
        SortKey::Columns(place) => SortKey::Columns(bytes[place].to_vec()),
    }
}

/// `util.sysstemsort.cols`, each part of the rule.
#[test]
fn a_key_is_the_bytes_of_the_columns() {
    let columns = |bytes: &str| SortKey::Columns(bytes.as_bytes().to_vec());
    assert_eq!(key(1, None, false, "aBc"), columns("aBc"));
    assert_eq!(key(1, None, true, "aBc[é"), columns("ABC[é"));
    assert_eq!(key(2, Some(3), false, "abcd"), columns("bc"));
    assert_eq!(key(1, None, false, ""), SortKey::Short(0));
    assert_eq!(key(3, None, false, "ab"), SortKey::Short(2));
    // The byte `00` stands for the last column only where the item ends just before it, and in a
    // column that is compared.
    assert_eq!(key(2, Some(4), false, "abc"), columns("bc\0"));
    assert_eq!(key(2, Some(5), false, "abc"), columns("bc"));
    assert_eq!(key(2, Some(3), false, "abc"), columns("bc"));
    assert_eq!(key(4, Some(4), false, "abc"), SortKey::Short(3));
    assert_eq!(key(1, Some(usize::MAX), false, "ab"), columns("ab"));
    // A short item is less than one with bytes in the columns, and less than a longer short one.
    assert!(SortKey::Short(9) < columns(""));
    assert!(SortKey::<Vec<u8>>::Short(1) < SortKey::Short(2));
}
