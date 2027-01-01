//! What an argument answers where a program meets it seldom, and the functions that take a value
//! which another one read.

use super::*;
use crate::{Invocation, run_program, run_program_collect_every_alloc};

/// What `source` writes, which is the same whether the collector runs or not. It can call
/// `try(expression)`, a routine that answers the value, or the code of the error and what is in
/// `ADDITIONAL`.
fn output_of(source: &str) -> String {
    let text = || {
        let shown = "\
::routine try
  signal on syntax
  interpret 'value =' arg(1)
  return value
syntax: c = condition('o')
  shown = c~code
  do item over c~additional; shown = shown '['item']'; end
  return shown
";
        format!("{source}{shown}").into_bytes()
    };
    let plain = run_program("/t.rex", text(), Invocation::none());
    let stderr = String::from_utf8_lossy(&plain.stderr);
    assert_eq!(plain.exit_code, 0, "{stderr}");
    let swept = run_program_collect_every_alloc("/t.rex", text(), Invocation::none());
    assert!(swept.collections > 0, "the stress mode did not collect");
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.exit_code, 0);
    String::from_utf8(plain.stdout).expect("the program writes text")
}

/// The code of `failure` and the texts that its message shows.
fn condition(failure: Failure) -> (u16, u16, Vec<String>) {
    let Failure::Raised(raised) = failure else {
        panic!("not a condition");
    };
    let shown = raised.additional.iter();
    let shown = shown.map(|text| String::from_utf8_lossy(text).into_owned());
    (raised.number, raised.sub, shown.collect())
}

/// A whole number has up to 18 digits, those of a computed one with more digits included, and
/// `NUMERIC DIGITS` plays no part (r[conv.whole.digits]).
#[test]
fn numeric_digits_play_no_part() {
    let out = output_of(
        "\
numeric digits 3
say '['try(\"'abcdef'~substr(1000)\")']' try(\"'abcdef'~substr(1.0001)\")
numeric digits 20
.local~long = 1000000000000000000 + 1
.local~most = .long - 2
.local~negative = -.long
say try(\"'abcdef'~substr(.long)\") '['try(\"'abcdef'~substr(.most)\")']'
say try(\"'abcdef'~substr(1, .negative)\") try(\"'abcdef'~copies(.long)\")
",
    );
    assert_eq!(
        out,
        "\
[] 93.924 [1.0001]
93.924 [1000000000000000001] []
93.923 [-1000000000000000001] 93.906 [1] [1000000000000000001]
"
    );
}

/// An instance of a subclass of `String` is read by its own characters, and nothing is sent to it
/// (r[conv.string.object]).
#[test]
fn an_instance_of_a_string_subclass_is_read_by_its_own_characters() {
    let out = output_of(
        "\
.local~sent = 0
say 'abcdef'~substr(.own~new('2'), .own~new('7'), .own~new('*')) 'aXa'~strip(.own~new('t'), .own~new('a'))
say 'abcdef'~pos(.own~new('cd')) .sent
::class own subclass string
::method makeString
  .local~sent = .sent + 1
  return '1'
::method request
  .local~sent = .sent + 1
  return '1'
",
    );
    assert_eq!(out, "bcdef** aX\n3 0\n");
}

/// An error keeps its code where the object's own `OBJECTNAME` or `DEFAULTNAME` raises a condition:
/// the object then has its default name (r[conv.string.answer.raised]).
#[test]
fn a_name_that_cannot_be_read() {
    let out = output_of(
        "\
do argument over .array~of('.own', '.inherited')
  say try(\"'abc'~left(\"argument\"~new)\") try(\"'abc'~left(5, \"argument\"~new)\")
  say try(\"'abc'~strip(\"argument\"~new)\")
end
::class own
::method makeString; return 'xx'
::method objectName; raise syntax 40.900 array('no name')
::class inherited
::method makeString; return 'xx'
::method defaultName; raise syntax 40.900 array('no default')
",
    );
    assert_eq!(
        out,
        "\
93.923 [an OWN] 93.922 [an OWN]
93.915 [BLT] [xx]
93.923 [an INHERITED] 93.922 [an INHERITED]
93.915 [BLT] [xx]
"
    );
}

/// The object is asked for its string value once, whether the argument is right or refused.
#[test]
fn an_object_is_asked_once() {
    let out = output_of(
        "\
.local~sent = ''
say try(\"'abc'~left(.asked~new(2))\") try(\"'abc'~left(.asked~new(-2))\") '|'.sent
.local~sent = ''
say try(\"'abc'~left(5, .asked~new('*'))\") try(\"'abc'~left(5, .asked~new('**'))\") '|'.sent
.local~sent = ''
say try(\"'abc'~strip(.asked~new('Bo'))\") try(\"'abc'~strip(.asked~new('x'))\") '|'.sent
::class asked
::method init; expose value; use arg value
::method makeString; expose value
  .local~sent = .sent value
  return value
",
    );
    assert_eq!(
        out,
        "\
ab 93.923 [an ASKED] | 2 -2
abc** 93.922 [an ASKED] | * **
abc 93.915 [BLT] [x] | Bo x
"
    );
}

/// The option of `Message~new` is an argument that errors name (r[class.index.args.missing]).
#[test]
fn the_argument_style_of_a_message_is_named() {
    let out = output_of(
        "\
say try(\".message~new(1, 'abs', , 2)\") try(\".message~new(1, 'abs', .nil, 2)\")
say try(\".message~new(1, 'abs', 'x', 2)\") try(\".message~new(-1, 'abs')~send\")
say try(\".message~new(5, '+', 'individual', 2)~send\")
say try(\".message~new(5, '+', 'array', .array~of(3))~send\")
",
    );
    assert_eq!(
        out,
        "\
88.901 [argument style] 88.909 [argument style]
93.915 [AI] [x] 1
7
8
"
    );
}

/// An argument is left out as `None` and past the end of the list alike, and only then.
#[test]
fn an_argument_that_is_left_out() {
    let mut interp = Interp::new();
    let interp = &mut interp;
    for args in [&[][..], &[None][..]] {
        assert_eq!(optional_length_argument(interp, args, 0).ok(), Some(None));
        assert_eq!(pad_method_argument(interp, args, 0).ok(), Some(None));
        assert_eq!(
            option_method_argument(interp, args, 0, "A").ok(),
            Some(None)
        );
        assert_eq!(
            optional_string_or_none_argument(interp, args, 0).ok(),
            Some(None)
        );
        assert_eq!(
            optional_string_method_argument(interp, args, 0).ok(),
            Some(Vec::new())
        );
        let numbered = required_position_argument(interp, args, 0).unwrap_err();
        assert_eq!(condition(numbered), (93, 903, vec!["1".into()]));
        let named = named_position_argument(interp, args, 0, "position").unwrap_err();
        assert_eq!(condition(named), (88, 901, vec!["position".into()]));
        let option = named_option_argument(interp, args, 0, "A", "style").unwrap_err();
        assert_eq!(condition(option), (88, 901, vec!["style".into()]));
        let refused = refuse_method_argument(interp, args, 0, Raised::invalid_length);
        assert_eq!(condition(refused), (93, 923, vec![String::new()]));
    }
    let null = [Some(interp.text(b""))];
    assert_eq!(
        optional_string_or_none_argument(interp, &null, 0).ok(),
        Some(Some(Vec::new()))
    );
}

/// The caller checks the range of a whole number, and a refused one shows as the argument was written.
#[test]
fn a_whole_number_whose_range_the_caller_checks() {
    let mut interp = Interp::new();
    let interp = &mut interp;
    let args = [Some(interp.text(b" -2.0 ")), Some(interp.text(b"2.5"))];
    let raise = Raised::invalid_position;
    let whole = whole_method_argument(interp, &args, 0, raise);
    assert_eq!(whole.ok(), Some(Some(-2)));
    let negative = refuse_method_argument(interp, &args, 0, raise);
    assert_eq!(condition(negative), (93, 924, vec![" -2.0 ".into()]));
    let broken = whole_method_argument(interp, &args, 1, raise).unwrap_err();
    assert_eq!(condition(broken), (93, 924, vec!["2.5".into()]));
}

/// A number that an address can't hold is in range, and counts as the largest length there is.
#[test]
fn a_number_past_the_addresses_is_the_largest_length() {
    let mut interp = Interp::new();
    let interp = &mut interp;
    let args = [Some(interp.text(b"4294967297"))];
    let expected = extent(4_294_967_297);
    assert!(expected > isize::MAX.unsigned_abs() || cfg!(target_pointer_width = "64"));
    let length = optional_length_argument(interp, &args, 0);
    assert_eq!(length.ok(), Some(Some(expected)));
    let position = required_position_argument(interp, &args, 0);
    assert_eq!(position.ok(), Some(expected));
    let count = optional_non_negative_argument(interp, &args, 0);
    assert_eq!(count.ok(), Some(Some(expected)));
}

/// The guarded method fast path agrees with the full Number conversion,
/// including above-18-digit tagged values that must still follow rounding.
#[test]
fn tagged_method_arguments_keep_the_whole_digit_rule() {
    let mut interp = Interp::new();
    for value in [
        correxxt_core::SMALL_INT_MIN,
        -1_000_000_000_000_000_000,
        -999_999_999_999_999_999,
        -1,
        0,
        1,
        7,
        50,
        4096,
        999_999_999_999_999_999,
        1_000_000_000_000_000_000,
        correxxt_core::SMALL_INT_MAX,
    ] {
        let handle = ObjRef::small_int(value).expect("a tagged integer");
        let expected = correxxt_num::Number::from_i64(value).whole_value(WHOLE_DIGITS);
        assert_eq!(
            whole_number(&mut interp, handle).expect("conversion"),
            expected,
            "{value}"
        );
    }
}

thread_local! {
    static WHOLE_NUMBER_CONVERSIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn count_whole_number_conversion() {
    WHOLE_NUMBER_CONVERSIONS.with(|count| count.set(count.get() + 1));
}

/// Admitted tags need no general Number conversion. The guard must still
/// hand larger tags and text back to the general conversion path.
#[test]
fn admitted_tagged_method_arguments_skip_number_conversion() {
    let mut interp = Interp::new();
    let before = WHOLE_NUMBER_CONVERSIONS.with(std::cell::Cell::get);
    for value in [
        -999_999_999_999_999_999,
        -1,
        0,
        1,
        7,
        4096,
        999_999_999_999_999_999,
    ] {
        let handle = ObjRef::small_int(value).expect("tagged integer");
        assert_eq!(
            whole_number(&mut interp, handle).expect("conversion"),
            Some(value)
        );
    }
    assert_eq!(WHOLE_NUMBER_CONVERSIONS.with(std::cell::Cell::get), before);
    let large = ObjRef::small_int(1_000_000_000_000_000_000).expect("tagged integer");
    assert_eq!(whole_number(&mut interp, large).expect("conversion"), None);
    let text = interp.text(b"7.0");
    assert_eq!(
        whole_number(&mut interp, text).expect("conversion"),
        Some(7)
    );
    assert_eq!(
        WHOLE_NUMBER_CONVERSIONS.with(std::cell::Cell::get),
        before + 2
    );
}
