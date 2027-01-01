use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Watch the directories as well as their files, so adding or removing a
/// chapter regenerates the module list even when no existing file changes.
fn chapters(dir: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    println!("cargo:rerun-if-changed={}", dir.display());
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            chapters(&path, paths)?;
        } else if path.extension() == Some(OsStr::new("md"))
            && path.file_name() != Some(OsStr::new("SUMMARY.md"))
        {
            paths.push(path);
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let mut paths = vec![root.join("README.md")];
    chapters(&root.join("docs"), &mut paths)?;
    paths.sort();

    // A test name such as docs_design_expressions identifies its chapter in
    // rustdoc's diagnostics. Reject names that would alias after sanitizing.
    let mut modules = BTreeMap::new();
    let mut source = String::new();
    for path in paths {
        println!("cargo:rerun-if-changed={}", path.display());
        let relative = path.strip_prefix(root).unwrap().with_extension("");
        let module: String = relative
            .to_str()
            .expect("documentation paths must be UTF-8")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        if let Some(previous) = modules.insert(module.clone(), path.clone()) {
            panic!("documentation module name collision {module}: {previous:?} and {path:?}");
        }
        writeln!(source, "#[doc = include_str!({path:?})]\nmod {module} {{}}").unwrap();
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("chapters.rs"), source)
}
