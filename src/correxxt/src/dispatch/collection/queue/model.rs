//! The queue is a sequence addressed by position, regardless of its store's layout.
//! Generate operations on the public Rexx methods and compare their answers and
//! the state after each operation with a Rust vector, including real NIL items.

use std::fmt::Write as _;
use std::time::Duration;

use hegel::{TestCase, generators as gs};

use crate::{Invocation, execute};

/// The item numbered zero is NIL, not an omitted item.
fn expression(value: u8) -> String {
    if value == 0 {
        ".nil".into()
    } else {
        value.to_string()
    }
}

fn shown(value: Option<u8>) -> String {
    match value {
        None | Some(0) => "The NIL object".into(),
        Some(value) => value.to_string(),
    }
}

/// Compare cardinality, emptiness, head, tail, all items in order, and a
/// selected index (which may be beyond the tail). In particular a NIL at a
/// held index is distinguished from a missing index by HASINDEX.
fn observe(program: &mut String, expected: &mut String, model: &[u8], index: usize) {
    writeln!(
        program,
        "say q~items q~size q~isEmpty q~peek q~lastItem\n\
         say 'items:' || q~allItems~makeString('L', ',')\n\
         say q~hasIndex({index}) q~at({index})"
    )
    .unwrap();
    writeln!(
        expected,
        "{} {} {} {} {}",
        model.len(),
        model.len(),
        u8::from(model.is_empty()),
        shown(model.first().copied()),
        shown(model.last().copied()),
    )
    .unwrap();
    let items: Vec<_> = model.iter().map(|&item| shown(Some(item))).collect();
    writeln!(expected, "items:{}", items.join(",")).unwrap();
    writeln!(
        expected,
        "{} {}",
        u8::from(index <= model.len()),
        shown(model.get(index - 1).copied())
    )
    .unwrap();
}

#[hegel::test(test_cases = 100)]
fn hegel_queue_operations_agree_with_a_vector(tc: TestCase) {
    let initial = tc.draw(gs::integers::<u8>().max_value(7));
    let operations = tc.draw(
        gs::vecs(gs::tuples3(
            gs::integers::<u8>().max_value(9),
            gs::integers::<u8>().max_value(7),
            gs::integers::<usize>().max_value(48),
        ))
        .min_size(1)
        .max_size(48),
    );
    // Every case starts with an observed write even when the generated
    // operations immediately empty the collection or only read absent indexes.
    let mut program = format!("q = .queue~new\nsay q~append({})\n", expression(initial));
    let mut expected = String::from("1\n");
    let mut model = vec![initial];
    observe(&mut program, &mut expected, &model, 1);

    for (operation, value, draw) in operations {
        let item = expression(value);
        let index = draw % (model.len() + 2) + 1;
        tc.event(match operation {
            0 => "append",
            1 => "queue",
            2 => "push",
            3 => "pull",
            4 => "delete",
            5 => "remove",
            6 => "insert",
            7 if !model.is_empty() => "put",
            8 => "empty",
            _ => "index read",
        });
        match operation {
            0 => {
                writeln!(program, "say q~append({item})").unwrap();
                model.push(value);
                writeln!(expected, "{}", model.len()).unwrap();
            }
            1 => {
                writeln!(program, "q~queue({item})").unwrap();
                model.push(value);
            }
            2 => {
                writeln!(program, "q~push({item})").unwrap();
                model.insert(0, value);
            }
            3 => {
                writeln!(program, "say q~pull").unwrap();
                let removed = if model.is_empty() {
                    None
                } else {
                    Some(model.remove(0))
                };
                writeln!(expected, "{}", shown(removed)).unwrap();
            }
            4 | 5 => {
                let method = if operation == 4 { "delete" } else { "remove" };
                writeln!(program, "say q~{method}({index})").unwrap();
                let removed = (index <= model.len()).then(|| model.remove(index - 1));
                writeln!(expected, "{}", shown(removed)).unwrap();
            }
            6 => {
                let after = draw % (model.len() + 1);
                let position = if after == 0 {
                    ".nil".into()
                } else {
                    after.to_string()
                };
                writeln!(program, "say q~insert({item}, {position})").unwrap();
                model.insert(after, value);
                writeln!(expected, "{}", after + 1).unwrap();
            }
            7 if !model.is_empty() => {
                let offset = draw % model.len();
                let index = offset + 1;
                writeln!(program, "q~put({item}, {index})").unwrap();
                model[offset] = value;
            }
            8 => {
                writeln!(program, "say (q~empty == q)").unwrap();
                model.clear();
                expected.push_str("1\n");
            }
            // A PUT into an empty queue is outside this property's domain;
            // exercise a read there instead.
            _ => {
                writeln!(program, "say q[{index}]").unwrap();
                writeln!(expected, "{}", shown(model.get(index - 1).copied())).unwrap();
            }
        }
        observe(&mut program, &mut expected, &model, index);
    }
    let outcome = execute(
        "/nonexistent/queue-model.rex",
        program.as_bytes().to_vec(),
        false,
        Invocation::none().with_deadline(Duration::from_secs(10)),
    );
    assert_eq!(outcome.exit_code, 0, "{program}\n{:?}", outcome.stderr);
    assert!(outcome.stderr.is_empty(), "{program}\n{:?}", outcome.stderr);
    assert_eq!(
        outcome.stdout,
        expected.as_bytes(),
        "{program}\nexpected:\n{expected}\nactual:\n{}",
        String::from_utf8_lossy(&outcome.stdout)
    );
}
