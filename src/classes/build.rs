//! Writes the table of the built-in classes, `data/builtin-classes.tsv`, as a
//! value of Rust for `src/native_classes.rs`, so that no start of the
//! interpreter has to read it.

#[path = "src/native_classes/reading.rs"]
mod reading;

use reading::{ClassRows, Rows};
use std::fmt::Write as _;
use std::path::Path;
use std::{env, fs};

const TABLE: &str = "data/builtin-classes.tsv";

fn main() {
    println!("cargo::rerun-if-changed={TABLE}");
    let table = fs::read_to_string(TABLE).unwrap_or_else(|error| panic!("{TABLE}: {error}"));
    let source = as_rust(&reading::read(&table));
    let out = env::var_os("OUT_DIR").expect("cargo names the directory");
    let out = Path::new(&out).join("builtin_classes.rs");
    fs::write(&out, source).unwrap_or_else(|error| panic!("{}: {error}", out.display()));
}

/// An expression for a `Table` with these rows. A string, a number and a list of
/// them are written in Rust as `Debug` shows them.
fn as_rust(rows: &Rows) -> String {
    let Rows {
        methods,
        private,
        protected,
        unguarded,
        classes,
    } = rows;
    let mut source = format!(
        "Table {{ methods: {methods}, private: &{private:?}, protected: &{protected:?}, \
         unguarded: &{unguarded:?}, classes: &[\n"
    );
    for class in classes {
        let ClassRows {
            id,
            in_environment,
            instance_methods,
            class_methods,
        } = class;
        writeln!(
            source,
            "Class {{ id: {id:?}, in_environment: {in_environment}, \
             instance_methods: &{instance_methods:?}, class_methods: &{class_methods:?} }},"
        )
        .expect("a string takes every text");
    }
    source + "] }"
}
