#[cfg(unix)]
use super::rexx_message;
use super::{strerror, substitute};

#[cfg(unix)]
#[test]
fn rexx_messages_are_found_by_message_number() {
    // The answer is the catalogue's own template, inserts still marked.
    let template = |major, sub| Some(correxxt_inventory::errors::lookup(major, sub).unwrap().text);
    assert_eq!(rexx_message(5), template(5, 0));
    assert_eq!(rexx_message(678), template(88, 907));
    assert_eq!(rexx_message(0), None);
    assert_eq!(rexx_message(-1), None);
}

#[test]
fn substitution_replaces_ampersand_digits_only() {
    let values = [b"abc".to_vec(), Vec::new(), b"&1".to_vec()];
    assert_eq!(substitute(b"&1 + &2 + &3 + &4", &values), b"abc +  + &1 + ");
    assert_eq!(substitute(b"&0 && &", &values), b"&0 && &");
    assert_eq!(substitute(b"&&1&", &values), b"&abc&");
}

/// The text is the standard library's error display less its own suffix,
/// which therefore has to be there for every number.
#[test]
fn strerror_text_drops_exactly_the_standard_library_suffix() {
    for number in (-300..=300).chain([i32::MIN, i32::MAX]) {
        let rendered = std::io::Error::from_raw_os_error(number).to_string();
        assert!(
            rendered.ends_with(&format!(" (os error {number})")),
            "{rendered}"
        );
    }
    assert_eq!(strerror(2), b"No such file or directory");
    // The C library's text for an unknown number is the host's (`docs/design/decisions.md`).
    let unknown: &[u8] = if cfg!(target_vendor = "apple") {
        b"Unknown error: -1"
    } else {
        b"Unknown error -1"
    };
    assert_eq!(strerror(-1), unknown);
}

/// A value the message refers to whose `STRING` raises: the raise is the
/// routine's answer, trapped as any raise from a routine is.
#[test]
fn a_raising_value_the_message_refers_to_is_trapped() {
    let source = b"signal on syntax\n\
        say SysFormatMessage('&1', .array~of(.k~new))\n\
        exit\n\
        syntax: say 'trapped' condition('O')~code condition('O')~message\n\
        exit\n\
        ::class k\n\
        ::method string\n\
        raise syntax 93.900 array('boom')\n";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(String::from_utf8_lossy(&outcome.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "trapped 93.900 boom.\n"
    );
}

/// A `MAKEARRAY` answering a string is not an array: 98.913.
#[test]
fn a_make_array_answering_a_string_is_not_an_array() {
    let source = b"signal on syntax\n\
        say SysFormatMessage('&1', .k~new)\n\
        exit\n\
        syntax: say 'trapped' condition('O')~code\n\
        exit\n\
        ::class k\n\
        ::method makearray\n\
        return 'not an array'\n";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "trapped 98.913\n");
}

/// **The array a `MAKEARRAY` answers is held while its values are
/// converted**: nothing else refers to a fresh one, and each value's `STRING`
/// allocates. Collecting at every allocation, an unheld array loses its
/// values.
#[test]
fn a_fresh_make_array_answer_outlives_its_values_string_methods() {
    let source = b"say SysFormatMessage('&1 / &2 / &3', .k~new)\n\
        ::class k\n\
        ::method makearray\n\
        return .array~of(.v~new(copies('first', 4)), .v~new(copies('second', 4)),\
        .v~new(copies('third', 4)))\n\
        ::class v\n\
        ::method init\n\
        expose t\n\
        use arg t\n\
        ::method string\n\
        expose t\n\
        x = copies('filler ', 50)\n\
        return t\n";
    let outcome = crate::run_program_collect_every_alloc(
        "/t.rex",
        source.to_vec(),
        crate::Invocation::none(),
    );
    assert!(outcome.collections > 0, "the mode collected nothing");
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "firstfirstfirstfirst / secondsecondsecondsecond / thirdthirdthirdthird\n"
    );
}
