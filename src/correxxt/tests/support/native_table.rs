//! The built-in classes' own methods, from the checked-in `src/classes/data/builtin-classes.tsv`,
//! for the native-or-Rexx column of `collection_scopes.rs` and `introspection_scopes.rs`, and the
//! Rexx routine that both ask for the arity column.

#![allow(dead_code)]

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// A method by the id of its class, `instance` or `class`, and its name in upper case.
pub type NativeMethod = (String, String, String);

/// The methods that are written in Rust.
pub fn native_methods() -> HashSet<NativeMethod> {
    let path = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../classes/data/builtin-classes.tsv"
    ));
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read the native table {}: {e}", path.display()));
    let mut methods = HashSet::new();
    let mut class = None;
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let columns: Vec<&str> = line.split('\t').collect();
        match columns[..] {
            ["class", id, _] => class = Some(id),
            ["method", _, _, "hidden", _] => {}
            ["method", name, arm, _, _] => {
                let class = class.expect("a method stands behind its class");
                methods.insert((class.to_string(), arm.to_string(), name.to_string()));
            }
            _ => panic!("{}: {line:?}", path.display()),
        }
    }
    methods
}

/// `most(receiver, name)`: how many arguments the method takes, as the condition 93.902 for a send
/// of twenty says, or `any` where there is none.
pub const MOST_ARGUMENTS: &str = "\
most: procedure
  use arg receiver, name
  signal on syntax name refused
  receiver~sendWith(translate(name), .array~new(20)~~fill(.nil))
  return \"any\"
refused:
  raised = condition(\"o\")
  if raised~code == \"93.902\" then return raised~additional[1]
  return \"any\"
";
