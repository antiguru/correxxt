//! The shipped packages read deeply nested and long input in time proportional to its size.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// How much deeper the deep input is than the shallow one.
const FACTOR: u32 = 8;

/// Asserts that the statement `work`, on the input that `build` makes for the depth in `depth`,
/// takes for a depth of `shallow * FACTOR` at most three times `FACTOR` as long as for
/// `shallow`. A cost that is quadratic in the depth takes `FACTOR` times `FACTOR` as long. Each
/// time is the best of three, as another process can only make one longer.
fn assert_cost_follows_depth(name: &str, package: &str, shallow: u32, build: &str, work: &str) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("package-input-cost-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the directory");
    let program = dir.join("main.rex");
    std::fs::write(
        &program,
        format!(
            "do depth over {shallow}, {}\n\
             {build}\n\
             best = ''\n\
             do 3\n\
             call time 'R'\n\
             {work}\n\
             spent = time('E')\n\
             if best == '' then best = spent\n\
             best = min(best, spent)\n\
             end\n\
             say best\n\
             end\n\
             ::requires '{package}'\n",
            shallow * FACTOR
        ),
    )
    .expect("the program");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&program)
        .stdin(Stdio::null())
        .output()
        .expect("rexx starts");
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let times: Vec<f64> = stdout
        .lines()
        .map(|line| line.parse().expect("a time"))
        .collect();
    let [short, long] = times[..] else {
        panic!("{stdout}{}", String::from_utf8_lossy(&output.stderr));
    };
    assert!(
        long <= short * f64::from(3 * FACTOR),
        "{name}: {short} s at depth {shallow}, {long} s at {FACTOR} times that"
    );
}

#[test]
fn nested_json_is_read_in_time_proportional_to_its_depth() {
    assert_cost_follows_depth(
        "json",
        "json.cls",
        25000,
        "text = copies('[', depth) || copies(']', depth)",
        "value = .Json~fromJson(text)",
    );
}

#[test]
fn nested_collections_are_summed_in_time_proportional_to_their_depth() {
    assert_cost_follows_depth(
        "checksum",
        "checksum.cls",
        500,
        "data = 'abc'\ndo depth\ndata = .Array~of(data)\nend",
        "sum = .Checksum~crc32~for(data)",
    );
}

#[test]
fn directives_are_found_in_time_proportional_to_the_documents() {
    assert_cost_follows_depth(
        "yaml",
        "yaml.cls",
        16000,
        "text = copies('%YAML 1.2' || '0a'x || '---' || '0a'x || '...' || '0a'x, depth)",
        "value = .Yaml~new~parseAll(text)",
    );
}

#[test]
fn a_row_is_read_in_time_proportional_to_its_fields() {
    assert_cost_follows_depth(
        "csv",
        "csvStream.cls",
        1000,
        "parse source . . program\n\
         name = filespec('Location', program)'row.csv'\n\
         call SysFileDelete name\n\
         call lineOut name, copies(copies('a', 200)',', depth)'\"q\"'\n\
         call lineOut name",
        "file = .csvStream~new(name)\nrow = file~csvLineIn\nfile~close",
    );
}
