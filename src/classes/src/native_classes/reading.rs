//! Reading the table of the built-in classes, whose first lines describe it.
//! The build script does this, and the tests.

use std::collections::{BTreeMap, BTreeSet};

/// What the table says. A method is known by a number, from 0 on. Classes that
/// have a method in common have the same number for it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Rows<'t> {
    /// How many methods there are.
    pub(super) methods: usize,
    pub(super) private: Vec<usize>,
    pub(super) protected: Vec<usize>,
    pub(super) unguarded: Vec<usize>,
    pub(super) classes: Vec<ClassRows<'t>>,
}

/// One class and what it has of its own.
#[derive(Debug, PartialEq)]
pub(super) struct ClassRows<'t> {
    pub(super) id: &'t str,
    /// Whether a program finds the class as `.NAME`.
    pub(super) in_environment: bool,
    /// The names with their methods, `None` for a name that is hidden.
    pub(super) instance_methods: Vec<(&'t str, Option<usize>)>,
    pub(super) class_methods: Vec<(&'t str, usize)>,
}

/// A line `class` with the lines `method` that follow it.
struct ClassLines<'t> {
    id: &'t str,
    in_environment: bool,
    methods: Vec<MethodLine<'t>>,
}

struct MethodLine<'t> {
    name: &'t str,
    side: Side,
    special: Special,
    /// The class whose function the method runs, where it isn't one of its own.
    function_of: Option<&'t str>,
}

/// Whether a method belongs to the instances or to the class object.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Instance,
    Class,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Special {
    Nothing,
    Private,
    Protected,
    Unguarded,
    Hidden,
}

/// The rows of `table`, the classes in its order.
///
/// # Panics
///
/// Where a line isn't as the table describes, or doesn't agree with another.
pub(super) fn read(table: &str) -> Rows<'_> {
    let mut classes: Vec<ClassLines> = Vec::new();
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        read_line(line, &mut classes).unwrap_or_else(|| panic!("can't read the line {line:?}"));
    }

    let mut rows = Rows::default();
    let mut met = BTreeSet::new();
    let mut functions = BTreeMap::new();
    for class in &classes {
        assert!(met.insert((class.id, None)), "{} is there twice", class.id);
        for line in &class.methods {
            let key = (line.side, line.name);
            let is_new = met.insert((class.id, Some(key)));
            assert!(is_new, "{} has {:?} twice", class.id, line.name);
            if line.special != Special::Hidden && line.function_of.is_none() {
                let method = rows.enter_method(line.special);
                functions.insert((class.id, key), (method, line.special));
            }
        }
    }

    for class in classes {
        let mut instance_methods = Vec::new();
        let mut class_methods = Vec::new();
        for line in class.methods {
            let (id, name) = (class.id, line.name);
            if line.special == Special::Hidden {
                instance_methods.push((name, None));
                continue;
            }
            let owner = line.function_of.unwrap_or(id);
            let &(method, special) = functions
                .get(&(owner, (line.side, name)))
                .unwrap_or_else(|| panic!("{id} names {owner} for {name:?}, which has none"));
            assert!(
                special == line.special,
                "{id} and {owner} say different things about {name:?}"
            );
            match line.side {
                Side::Instance => instance_methods.push((name, Some(method))),
                Side::Class => class_methods.push((name, method)),
            }
        }
        rows.classes.push(ClassRows {
            id: class.id,
            in_environment: class.in_environment,
            instance_methods,
            class_methods,
        });
    }
    rows
}

impl Rows<'_> {
    /// The number of a new method.
    fn enter_method(&mut self, special: Special) -> usize {
        let method = self.methods;
        self.methods += 1;
        match special {
            Special::Private => self.private.push(method),
            Special::Protected => self.protected.push(method),
            Special::Unguarded => self.unguarded.push(method),
            Special::Nothing | Special::Hidden => {}
        }
        method
    }
}

/// Adds what `line` says to `classes`. `None` if it can't be read.
fn read_line<'t>(line: &'t str, classes: &mut Vec<ClassLines<'t>>) -> Option<()> {
    let columns: Vec<&str> = line.split('\t').collect();
    match columns[..] {
        ["class", id, found] => classes.push(ClassLines {
            id,
            in_environment: match found {
                "environment" => true,
                "unnamed" => false,
                _ => return None,
            },
            methods: Vec::new(),
        }),
        ["method", name, side, special, class] => {
            let side = match side {
                "instance" => Side::Instance,
                "class" => Side::Class,
                _ => return None,
            };
            let special = match special {
                "-" => Special::Nothing,
                "private" => Special::Private,
                "protected" => Special::Protected,
                "unguarded" => Special::Unguarded,
                "hidden" if side == Side::Instance && class == "-" => Special::Hidden,
                _ => return None,
            };
            classes.last_mut()?.methods.push(MethodLine {
                name,
                side,
                special,
                function_of: (class != "-").then_some(class),
            });
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lines` with `/` for the tabs.
    fn table(lines: &[&str]) -> String {
        lines.join("\n").replace('/', "\t")
    }

    #[test]
    fn what_the_lines_say() {
        let table = table(&[
            "# A/comment",
            "class/One/unnamed",
            "method/M/instance/unguarded/Two",
            "method/ /instance/private/-",
            "method//class/protected/-",
            "class/Two/environment\r",
            "method/M/class/-/-",
            "method/M/instance/unguarded/-\r",
            "method//instance/hidden/-",
            "class/Three/environment",
            "method/M/class/-/Two",
            "",
        ]);
        let class = |id, in_environment, instance: &[_], class: &[_]| ClassRows {
            id,
            in_environment,
            instance_methods: instance.to_vec(),
            class_methods: class.to_vec(),
        };
        let expected = Rows {
            methods: 4,
            private: vec![0],
            protected: vec![1],
            unguarded: vec![3],
            classes: vec![
                class("One", false, &[("M", Some(3)), (" ", Some(0))], &[("", 1)]),
                class("Two", true, &[("M", Some(3)), ("", None)], &[("M", 2)]),
                class("Three", true, &[], &[("M", 2)]),
            ],
        };
        assert_eq!(read(&table), expected);
    }

    #[test]
    fn a_line_that_cannot_be_read_is_none() {
        let read_line = |line: &str, before: &str| {
            let (line, before) = (line.replace('/', "\t"), before.replace('/', "\t"));
            let mut classes = Vec::new();
            if !before.is_empty() {
                super::read_line(&before, &mut classes).expect("a line of a class");
            }
            super::read_line(&line, &mut classes)
        };
        let class = "class/C/environment";
        for line in ["method/M/instance/-/-", "method/M/instance/hidden/-"] {
            assert_eq!(read_line(line, class), Some(()));
            assert_eq!(read_line(line, ""), None, "no class before it");
        }
        for line in [
            "",
            "klass/C/environment",
            "class/C",
            "class/C/somewhere",
            "class/C/environment/-",
            "method/M/instance/-",
            "method/M/instance/-/-/-",
            "method/M/both/-/-",
            "method/M/instance/abstract/-",
            "method/M/class/hidden/-",
            "method/M/instance/hidden/C",
        ] {
            assert_eq!(read_line(line, class), None, "{line:?}");
        }
    }

    #[test]
    #[should_panic(expected = r#"can't read the line "class""#)]
    fn a_line_that_cannot_be_read() {
        read("# C\nclass");
    }

    #[test]
    #[should_panic(expected = "C is there twice")]
    fn a_class_twice() {
        read(&table(&["class/C/environment", "class/C/unnamed"]));
    }

    #[test]
    #[should_panic(expected = r#"C has "M" twice"#)]
    fn a_method_twice() {
        read(&table(&[
            "class/C/environment",
            "method/M/class/-/-",
            "method/M/instance/-/-",
            "method/M/instance/hidden/-",
        ]));
    }

    #[test]
    #[should_panic(expected = r#"D names C for "M", which has none"#)]
    fn a_method_in_common_that_only_the_class_object_has() {
        read(&table(&[
            "class/C/environment",
            "method/M/class/-/-",
            "class/D/environment",
            "method/M/instance/-/C",
        ]));
    }

    /// A class that has the method from a third one doesn't count.
    #[test]
    #[should_panic(expected = r#"E names D for "M", which has none"#)]
    fn a_method_in_common_by_a_detour() {
        read(&table(&[
            "class/C/environment",
            "method/M/instance/-/-",
            "class/D/environment",
            "method/M/instance/-/C",
            "class/E/environment",
            "method/M/instance/-/D",
        ]));
    }

    #[test]
    #[should_panic(expected = r#"D and C say different things about "M""#)]
    fn a_method_in_common_that_only_one_calls_private() {
        read(&table(&[
            "class/C/environment",
            "method/M/instance/-/-",
            "class/D/environment",
            "method/M/instance/private/C",
        ]));
    }
}
