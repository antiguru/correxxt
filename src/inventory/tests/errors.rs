use correxxt_cast::CastFrom;
use correxxt_inventory::errors;

#[test]
fn every_message_of_the_table_is_present() {
    // 56 majors + 712 submessages = 768 from the catalogue, and correxxt's
    // own 101.27: the rows of `data/errors.tsv`.
    assert_eq!(errors::MESSAGES.len(), 769);
    assert_eq!(errors::MESSAGES.iter().filter(|m| m.sub == 0).count(), 56);
}

#[test]
fn a_major_carries_its_own_text_with_no_substitutions() {
    let m = errors::lookup(3, 0).expect("error 3 exists");
    assert_eq!(m.symbol, "Error_Program_unreadable");
    assert_eq!(m.number, 3);
    assert!(!m.text.contains('&'), "a major text has no insert");
    assert_eq!(arity(errors::E3_0), 0);
}

#[test]
fn a_submessage_is_keyed_by_the_pair_and_takes_its_inserts_by_position() {
    let m = errors::lookup(3, 1).expect("error 3.001 exists");
    assert_eq!(m.number, 200, "MessageNumber is independent of the code");
    assert_eq!(m.symbol, "Error_Program_unreadable_name");
    assert!(m.text.contains("&1"), "insert 1 is shown");
    assert_eq!(arity(errors::E3_1), 1);
}

#[test]
fn error_13_is_invalid_character_in_program() {
    let m = errors::lookup(13, 0).expect("error 13 exists");
    assert_eq!(m.symbol, "Error_Invalid_character");
}

/// The `N` a message constant's type carries.
fn arity<const N: usize>(_: errors::Msg<N>) -> usize {
    N
}

/// The highest `&k` in the text of `(major, sub)`.
fn highest_placeholder(code: (u16, u16)) -> usize {
    let text = errors::lookup(code.0, code.1)
        .expect("the constant names a row")
        .text;
    text.split('&')
        .skip(1)
        .filter_map(|rest| rest.chars().next()?.to_digit(10))
        .max()
        .map_or(0, usize::cast_from)
}

#[test]
fn every_text_shows_only_inserts_its_constant_takes() {
    let mut wrong = Vec::new();
    for &(code, n) in errors::ARITIES {
        if highest_placeholder(code) > n {
            wrong.push(code);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(errors::ARITIES.len(), errors::MESSAGES.len());
    assert_eq!(arity(errors::E13_1), 2);
    assert_eq!(arity(errors::E10_2), 3);
    // A message may take an insert its text does not show.
    assert_eq!(arity(errors::E89_1), 1);
}

#[test]
fn a_message_with_no_placeholder_takes_no_inserts() {
    let _: errors::Msg<0> = errors::E8_2;
    assert_eq!(highest_placeholder(errors::E8_2.code()), 0);
    assert_eq!(errors::E8_2.code(), (8, 2));
}

/// The checked-in table the constants' arities are generated from.
fn table() -> correxxt_upstream::errors::Table {
    let text = std::fs::read_to_string("data/errors.tsv").expect("data/errors.tsv is checked in");
    correxxt_upstream::errors::Table::from_tsv(&text)
}

#[test]
fn every_constants_arity_is_its_tables_insert_count() {
    let table = table();
    assert_eq!(errors::ARITIES.len(), table.rows.len());
    for (row, &(code, n)) in table.rows.iter().zip(errors::ARITIES) {
        assert_eq!(code, (row.major, row.sub));
        assert_eq!(n, row.inserts, "{code:?}");
    }
}

#[test]
fn a_rendered_position_never_exceeds_the_insert_count() {
    for row in &table().rows {
        let code = (row.major, row.sub);
        assert!(
            row.rendered.iter().all(|&k| (1..=row.inserts).contains(&k)),
            "{code:?}"
        );
    }
}

#[test]
fn every_overridden_row_carries_its_override() {
    let table = table();
    for &(code, n) in correxxt_upstream::errors::ARITY_OVERRIDES {
        let row = table
            .rows
            .iter()
            .find(|r| (r.major, r.sub) == code)
            .expect("an override names a row");
        assert_eq!(row.inserts, n, "{code:?}");
    }
}

/// Every message is found by its own code, and a code beside one is not.
#[test]
fn lookup_finds_each_message_by_its_code() {
    for message in errors::MESSAGES {
        let found = errors::lookup(message.major, message.sub).expect("a code of the table");
        assert!(
            std::ptr::eq(found, message),
            "{}.{} finds {}.{}",
            message.major,
            message.sub,
            found.major,
            found.sub
        );
    }
    for (major, sub) in [(0, 0), (3, 999), (u16::MAX, u16::MAX)] {
        assert!(errors::lookup(major, sub).is_none(), "{major}.{sub}");
    }
}

#[test]
fn substitutes_catalogue_digits_without_rescanning_inserts() {
    assert_eq!(errors::substitute("&1 and &2", &["a", "b"]), b"a and b");
    assert_eq!(
        errors::substitute("… &1 … &2", &["&2", "X"]),
        "… &2 … X".as_bytes()
    );
    assert_eq!(errors::substitute("&1 &9 &", &["a"]), b"a &9 &");
    assert_eq!(
        errors::substitute("&12 &0 &é", &["a"]),
        "a2 &0 &é".as_bytes()
    );
}
