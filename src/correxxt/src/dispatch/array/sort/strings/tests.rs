use super::super::Order;
use super::sorted;
use crate::Interp;

/// What `source` prints. It runs normally and collecting at every allocation, which have to agree.
fn output(source: &str) -> String {
    let source = source.as_bytes().to_vec();
    let normal = crate::run_program("/t.rex", source.clone(), crate::Invocation::none());
    let stressed =
        crate::run_program_collect_every_alloc("/t.rex", source, crate::Invocation::none());
    assert_eq!(String::from_utf8_lossy(&normal.stderr), "");
    assert_eq!(normal.stdout, stressed.stdout);
    String::from_utf8(normal.stdout).unwrap()
}

/// Strings of every kind, with equal ones and ones that differ in case alone. The numbers come
/// from arithmetic, so that they have no text yet. The many that are equal but for case show an
/// order that isn't stable.
const STRINGS: &str = "strings = .array~of('b', 'a', 'B', 'A', '', ' ', 'a ', 'a' || '00'x, 'a' || '1F'x, 'FF'x, '80'x, -\n\
     '[', '_', 'abcdefgh long one', 'ABCDEFGH long one', 'abcdefgh long', 'Abcdefgh long One', 'abcdefgh long one', -\n\
     10, 9, '010', '9.0', '1e1', -1, 1 / 3, 2 / 3, 1e30 * 2.5, 123456789 * 1, 0.5 + 0.25, 7 + 3, 'zz' || 1)\n\
     do i = 1 to 32; strings~append('kL'); strings~append('Kl'); end\n";

/// Every built-in comparator, and none, orders strings as a program's own comparator does that
/// sends the same message.
#[test]
fn strings_are_in_the_order_of_the_messages_that_are_not_sent() {
    let printed = output(&format!(
        "{STRINGS}\
         call same strings~section(1)~sort, 'compareTo', 1\n\
         call same strings~section(1)~stableSort, 'compareTo', 1\n\
         call same strings~section(1)~stableSortWith(.comparator~new), 'compareTo', 1\n\
         call same strings~section(1)~sortWith(.caselessComparator~new), 'caselessCompareTo', 1\n\
         call same strings~section(1)~sortWith(.descendingComparator~new), 'compareTo', -1\n\
         call same strings~section(1)~sortWith(.caselessDescendingComparator~new), 'caselessCompareTo', -1\n\
         exit\n\
         same: use arg got, message, sign\n\
         expected = strings~section(1)~stableSortWith(.own~new(message, sign))\n\
         ok = got~items = expected~items\n\
         do i = 1 to expected~items\n\
           if got[i] \\== expected[i] then ok = 0\n\
         end\n\
         say message sign ok got~items\n\
         return\n\
         ::class own\n\
         ::method init\n\
           expose message sign\n\
           use arg message, sign\n\
         ::method compare\n\
           expose message sign\n\
           use arg left, right\n\
           return sign * left~send(message, right)\n"
    ));
    assert_eq!(
        printed,
        "compareTo 1 1 95\ncompareTo 1 1 95\ncompareTo 1 1 95\ncaselessCompareTo 1 1 95\n\
         compareTo -1 1 95\ncaselessCompareTo -1 1 95\n"
    );
}

/// One item that isn't a plain string, wherever it stands, and the messages are sent: an instance
/// of a subclass, a string with a method of its own, and an object that is no string. The later of
/// two items is the one that is asked, so an item in the first place isn't.
#[test]
fn one_item_with_a_method_of_its_own_is_asked() {
    for item in [
        ".sub~new('m')",
        ".string~enhanced(.methods, 'm')",
        ".other~new",
    ] {
        for place in 1..=4 {
            let mut items = vec!["'d'", "'x'", "'a'"];
            items.insert(place - 1, item);
            let items = items.join(", ");
            let printed = output(&format!(
                "a = .array~of({items}); .local~asked = 0\n\
                 a~sort\n\
                 say a[1] a[2] a[3] a[4] (.asked > 0)\n\
                 ::method compareTo\n\
                   .local~asked = .asked + 1\n\
                   return 'm'~compareTo(arg(1))\n\
                 ::class sub subclass string\n\
                 ::method compareTo\n\
                   .local~asked = .asked + 1\n\
                   return 'm'~compareTo(arg(1))\n\
                 ::class other\n\
                 ::method compareTo\n\
                   .local~asked = .asked + 1\n\
                   return 'm'~compareTo(arg(1))\n\
                 ::method makestring\n\
                   return 'm'\n"
            ));
            let asked = i32::from(place > 1);
            assert_eq!(printed, format!("a d m x {asked}\n"), "{item} at {place}");
        }
    }
}

/// An item that has no string value and no `compareTo` ends the sort, and the array stays as it was.
#[test]
fn an_item_that_no_string_can_be_compared_with_ends_the_sort() {
    let printed = output(
        "do last over .nil, .object~new\n\
           a = .array~of('c', 'b', last, 'a')\n\
           call try a\n\
         end\n\
         exit\n\
         try: use arg a\n\
         signal on syntax\n\
         a~sort\n\
         say 'no error'\n\
         return\n\
         syntax: say condition('o')~code a[1] a[2] a[4]\n\
         return\n",
    );
    assert_eq!(printed, "97.1 c b a\n97.1 c b a\n");
}

/// A comparator is asked where it is not one of the interpreter's own as it was made: an instance
/// of a subclass, one with a method of its own, and one of a class that the program put in the
/// place of a name.
#[test]
fn a_comparator_with_a_method_of_its_own_is_asked() {
    for comparator in [
        ".mine~new",
        ".caselessComparator~enhanced(.methods)",
        ".environment~comparator~new",
    ] {
        let printed = output(&format!(
            ".environment~comparator = .other\n\
             .local~asked = 0\n\
             say .array~of('b', 'a', 'c')~stableSortWith({comparator})~makeString('L', ' ') (.asked > 0)\n\
             ::method compare\n\
               .local~asked = .asked + 1\n\
               return arg(2)~compareTo(arg(1))\n\
             ::class mine subclass descendingComparator\n\
             ::method compare\n\
               .local~asked = .asked + 1\n\
               return arg(2)~compareTo(arg(1))\n\
             ::class other\n\
             ::method compare\n\
               .local~asked = .asked + 1\n\
               return arg(2)~compareTo(arg(1))\n"
        ));
        assert_eq!(printed, "c b a 1\n", "{comparator}");
    }
}

/// Plain strings are put in order here, and `None` is left for everything else.
#[test]
fn only_plain_strings_are_sorted_without_messages() {
    let mut interp = Interp::new();
    let long = interp.text(b"longer than a reference holds");
    interp.roots.activity_mut().push_temp(long);
    let short = interp.text(b"a");
    let number = correxxt_core::ObjRef::small_int(10).unwrap();
    assert_eq!(
        sorted(&mut interp, &Order::CompareTo, &[long, short, number]),
        Some(vec![number, short, long])
    );
    assert_eq!(
        sorted(
            &mut interp,
            &Order::CompareTo,
            &[long, short, correxxt_core::ObjRef::NIL]
        ),
        None
    );
}
