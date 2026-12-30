//! These checks compile the production initializer macro from its source.
//! The successful control ensures a missing compiler or invalid harness
//! cannot turn a failed compilation into a passing negative test.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn compile(scratch: &Path, name: &str, body: &str) -> Output {
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inplace.rs");
    let source = scratch.join(format!("{name}.rs"));
    std::fs::write(
        &source,
        format!("#![deny(unsafe_code)]\n#[path = {module:?}]\nmod inplace;\n{body}\n"),
    )
    .expect("write compiler fixture");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    Command::new(rustc)
        .arg("--edition=2024")
        .arg("--emit=metadata")
        .arg("--out-dir")
        .arg(scratch)
        .arg(&source)
        .output()
        .expect("rustc runs")
}

#[test]
fn in_place_struct_initializers_require_complete_aligned_safe_fields() {
    let scratch = (0..)
        .find_map(|attempt| {
            let path = std::env::temp_dir()
                .join(format!("correxxt-inplace-{}-{attempt}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => Some(Scratch(path)),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(err) => panic!("create compiler fixture directory: {err}"),
            }
        })
        .expect("one unused directory");
    let good = compile(
        &scratch.0,
        "complete",
        "struct Pair { a: u8, #[cfg(any())] hidden: u8, b: String }\n\
         fn main() { let p: Box<Pair> = inplace::boxed(inplace::init!(Pair {\
         a: 1, #[cfg(any())] hidden: 2, b: Default::default() }));\
         assert_eq!(p.a, 1); assert!(p.b.is_empty()); }",
    );
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );

    for (name, body, diagnostic) in [
        (
            "missing",
            "struct Pair { a: u8, b: u8 }\n\
             fn main() { let _: Box<Pair> = inplace::boxed(inplace::init!(Pair { a: 1 })); }",
            "error[E0063]",
        ),
        (
            "duplicate",
            "struct Pair { a: u8, b: u8 }\n\
             fn main() { let _: Box<Pair> = inplace::boxed(inplace::init!(Pair { a: 1, a: 2, b: 3 })); }",
            "error[E0062]",
        ),
        (
            "packed",
            "#[repr(packed)] struct Pair { a: u8, b: u32 }\n\
             fn main() { let _: Box<Pair> = inplace::boxed(inplace::init!(Pair { a: 1, b: 2 })); }",
            "error[E0793]",
        ),
        (
            "unsafe_expression",
            concat!(
                "struct Pair { a: u8 }\n\
                 fn main() { let _: Box<Pair> = inplace::boxed(inplace::init!(Pair { a: ",
                "unsafe",
                " { std::mem::zeroed::<u8>() } })); }",
            ),
            "usage of an `unsafe` block",
        ),
    ] {
        let out = compile(&scratch.0, name, body);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && stderr.contains(diagnostic),
            "{name}: {stderr}"
        );
    }
}
