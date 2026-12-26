use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt as _;
use std::path::PathBuf;
use std::time::Duration;

use super::group_runner::{interpreter_bin, started_in_file};
use super::{
    CapKind, CrateSettings, GroupRun, check_path, crate_bin, crate_run_once,
    crate_side_environment, discover_groups, end_reason, expected_set_in, floor_from, marker,
    resolve, run_group_on_crate_within, run_group_on_oracle_from, service_binaries, testbinaries,
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/suite/fixtures")
}

fn settings() -> CrateSettings {
    CrateSettings {
        root: root(),
        floor: Duration::from_secs(60),
        max_runs: 60,
    }
}

fn crate_run(settings: &CrateSettings, group: &str) -> GroupRun {
    run_group_on_crate_within(settings, "", group, &BTreeSet::new(), settings.floor)
}

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

const REFUSAL: &str =
    "correxxt: OBJECTNAME= on a String is refused because a String is value-based (Deviation 36)";

#[test]
fn a_refusal_ends_the_run_and_the_next_run_goes_past_it() {
    let run = crate_run(&settings(), "RefusedCall");
    assert_eq!(run.group, "RefusedCall");
    assert_eq!(run.iterations, 2);
    assert_eq!(
        run.blocked,
        BTreeMap::from([("TEST_B".to_string(), REFUSAL.to_string())])
    );
    assert_eq!(
        run.started,
        names(&["TEST_A", "TEST_B", "TEST_C", "TEST_D"])
    );
    assert_eq!(run.passed, names(&["TEST_A", "TEST_C"]));
    assert_eq!(run.failed, names(&["TEST_D"]));
    assert_eq!(run.blocked_at_load, None);
    assert!(run.ended_normally);
    assert!(run.expected.is_empty());
}

#[test]
fn a_refusal_at_load_is_blocked_at_load_after_one_run() {
    let run = crate_run(&settings(), "RefusedProlog");
    assert_eq!(run.iterations, 1);
    assert_eq!(run.blocked_at_load.as_deref(), Some(REFUSAL));
    assert!(run.started.is_empty());
    assert!(run.blocked.is_empty());
    assert!(run.passed.is_empty() && run.failed.is_empty());
    assert!(!run.ended_normally);
}

#[test]
fn a_test_that_hangs_is_renamed_out_and_the_next_run_proceeds() {
    let settings = CrateSettings {
        floor: Duration::from_secs(5),
        ..settings()
    };
    let run = crate_run(&settings, "Hangs");
    assert_eq!(run.iterations, 2);
    assert_eq!(run.blocked.keys().collect::<Vec<_>>(), ["TEST_B"]);
    assert!(
        run.blocked["TEST_B"].starts_with("timeout"),
        "{:?}",
        run.blocked
    );
    assert_eq!(run.passed, names(&["TEST_A", "TEST_C"]));
    assert!(run.ended_normally);
}

#[test]
fn a_fractional_deadline_is_not_truncated_to_whole_seconds() {
    let run = scratch_run("fractional-deadline");
    let (process, started) = crate_run_once(
        &root(),
        &run,
        "",
        "Hangs",
        &BTreeSet::new(),
        Duration::from_millis(1700),
    );
    assert!(started.contains(&"TEST_B".to_string()), "{started:?}");
    assert!(
        process.took >= Duration::from_millis(1550),
        "{:?}",
        process.took
    );
    let _ = fs::remove_dir_all(run);
}

#[test]
fn the_marker_file_names_the_test_a_kill_at_the_bound_ended_in() {
    let run = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("suite-kill-{}", std::process::id()))
        .join("run");
    let (process, tests) = crate_run_once(
        &root(),
        &run,
        "",
        "Hangs",
        &BTreeSet::new(),
        Duration::from_secs(5),
    );
    assert_eq!(process.run.status, Some(137));
    assert_eq!(tests, ["TEST_A", "TEST_B"]);
    assert_eq!(started_in_file(&marker(&run)), tests);
    fs::remove_dir_all(run.parent().expect("a parent")).expect("cannot remove the run");
}

#[test]
fn the_run_cap_stops_a_group_that_hangs_on_every_test() {
    let settings = CrateSettings {
        floor: Duration::from_secs(5),
        max_runs: 2,
        ..settings()
    };
    let run = crate_run(&settings, "HangsEverywhere");
    assert_eq!(run.iterations, 2);
    assert_eq!(run.started, names(&["TEST_A", "TEST_B"]));
    assert_eq!(
        run.blocked.keys().cloned().collect::<BTreeSet<_>>(),
        names(&["TEST_A", "TEST_B"])
    );
    assert!(run.passed.is_empty());
    assert!(!run.ended_normally);
}

#[test]
fn the_crate_run_is_under_its_address_space_limit() {
    let run = crate_run(&settings(), "AddressSpace");
    assert_eq!(run.cap, CapKind::CrateLimit);
    assert_eq!(run.passed, names(&["TEST_LIMIT"]));
}

#[test]
fn the_crate_side_finds_its_own_rexx_and_rexxc() {
    let run = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("suite-path-{}", std::process::id()))
        .join("run");
    fs::create_dir_all(&run).expect("the run directory");
    let bin = crate_bin(&run);
    let path = crate_side_environment(&run)
        .into_iter()
        .find(|(name, _)| name == b"PATH")
        .map(|(_, value)| String::from_utf8(value).expect("a UTF-8 PATH"))
        .expect("a PATH");
    assert_eq!(
        path,
        format!(
            "{}:{}:/usr/local/bin:/usr/bin:/bin",
            bin.display(),
            testbinaries().display()
        )
    );
    assert_eq!(check_path(&path, &bin), Ok(()));
    for binary in service_binaries() {
        let name = binary.file_name().expect("a file name");
        assert_eq!(
            fs::read(bin.join(name)).expect("the crate's service binary"),
            fs::read(&binary).expect("the service binary"),
            "{} beside rexx",
            name.to_string_lossy()
        );
    }
    assert_eq!(resolve("rexx", &path), Some(bin.join("rexx")));
    assert_eq!(
        fs::read(bin.join("rexx")).expect("the crate's rexx"),
        fs::read(env!("CARGO_BIN_EXE_rexx")).expect("rexx")
    );
    assert_eq!(
        fs::canonicalize(bin.join("rexx")).expect("the crate's rexx"),
        bin.canonicalize().expect("the bin").join("rexx"),
        "a symlink resolves to the target directory, where no samples are"
    );
    assert!(
        bin.join("../samples/factor.rex").is_file(),
        "the samples beside the bin"
    );
    assert_eq!(resolve("rexxc", &path), Some(bin.join("rexxc")));
    assert_eq!(
        fs::read(bin.join("rexxc")).expect("the crate's rexxc"),
        fs::read(env!("CARGO_BIN_EXE_rexxc")).expect("rexxc")
    );
    assert!(check_path("/usr/bin:/bin", &bin).is_err());
    fs::remove_file(bin.join("rexxc")).expect("the crate's rexxc");
    assert!(check_path(&path, &bin).is_err(), "no rexxc in the bin");
    fs::remove_dir_all(run.parent().expect("a parent")).expect("cannot remove the run");
}

#[test]
fn the_crate_side_loads_a_package_that_requires_its_own_directory() {
    let run = scratch_run("package-directory");
    fs::create_dir_all(&run).expect("the run directory");
    let bin = crate_bin(&run);
    let [rxapi, _, _] = service_binaries();
    let service = super::PrivateService::new(super::Side::Crate, Some(rxapi))
        .expect("a private API service directory");
    let program = run.join("requires-parser.rex");
    fs::write(&program, "say .Rexx.Parser~id\n::requires 'parser.cls'\n").expect("the program");
    let output = std::process::Command::new(bin.join("rexx"))
        .arg(&program)
        .current_dir(&run)
        .env_clear()
        .envs(
            crate_side_environment(&run)
                .into_iter()
                .map(|(name, value)| (OsString::from_vec(name), OsString::from_vec(value))),
        )
        .env("REXX_API_DIR", service.dir())
        .output()
        .expect("the crate's rexx runs");
    assert_eq!(
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
            output.status.code()
        ),
        ("REXX.PARSER\n".to_string(), String::new(), Some(0))
    );
    fs::remove_dir_all(run.parent().expect("a parent")).expect("cannot remove the run");
}

/// A fresh `run` directory below the target's temporary directory.
fn scratch_run(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("suite-{name}-{}", std::process::id()))
        .join("run")
}

#[test]
fn sysfiletree_launches_use_distinct_populated_child_temporary_directories() {
    let parent_tmpdir = std::env::var_os("TMPDIR");
    let private = scratch_run("sysfiletree-isolation-source");
    let observation = private.parent().unwrap().join("observed.txt");
    let group = "base/rexxutil/SysFileTree.testGroup";
    let source = root().join("temporary_directory").join(group);
    let target = private.join(group);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    let text = fs::read_to_string(source).unwrap().replace(
        "OBSERVATION_PATH_LITERAL",
        &format!("'{}'", observation.to_string_lossy().replace('\'', "''")),
    );
    fs::write(target, text).unwrap();
    let oracle =
        run_group_on_oracle_from(&private, "base/rexxutil", "SysFileTree", &BTreeSet::new());
    let settings = CrateSettings {
        root: private.clone(),
        ..settings()
    };
    let ours = run_group_on_crate_within(
        &settings,
        "base/rexxutil",
        "SysFileTree",
        &BTreeSet::new(),
        settings.floor,
    );
    let observed = fs::read_to_string(&observation).expect("external child observations");
    eprintln!("SysFileTree oracle={oracle:#?} crate={ours:#?}\n{observed}");
    assert_eq!(std::env::var_os("TMPDIR"), parent_tmpdir);
    for run in [&oracle, &ours] {
        assert!(run.ended_normally, "{run:#?}");
        assert_eq!(run.iterations, 1, "{run:#?}");
        assert!(run.blocked.is_empty(), "{run:#?}");
        assert!(run.failed.is_empty(), "{run:#?}");
        assert_eq!(run.passed, names(&["TEST_TEMPORARY_DIRECTORY"]));
    }
    let paths: Vec<PathBuf> = observed
        .lines()
        .filter_map(|line| line.strip_prefix("TMPDIR="))
        .map(PathBuf::from)
        .collect();
    assert_eq!(paths.len(), 2);
    assert_ne!(paths[0], paths[1]);
    for path in paths {
        assert_eq!(path.file_name().unwrap(), "sysfiletree-tmp");
        assert!(!path.exists(), "child work survived cleanup: {path:?}");
        assert!(!path.parent().unwrap().exists());
    }
    assert_eq!(
        observed
            .lines()
            .filter_map(|line| line.strip_prefix("NAMES="))
            .collect::<Vec<_>>(),
        ["stable-directory stable-file.txt"; 2]
    );
    assert!(observation.is_file());
    fs::remove_dir_all(private.parent().unwrap()).unwrap();
}

#[test]
fn sysfiletree_temporary_directory_selection_is_exact() {
    let run = scratch_run("temporary-directory-selection");
    for (group, selected) in [
        ("base/rexxutil/SysFileTree", true),
        ("SysFileTree", false),
        ("base/rexxutil/platform/windows/SysFileTree", false),
        ("base/class/Stream", false),
    ] {
        assert_eq!(
            super::launch::temporary_directory(&run, group),
            selected.then(|| run.join("sysfiletree-tmp")),
            "{group}"
        );
    }
    let other = scratch_run("other-temporary-directory-selection");
    assert_ne!(
        super::launch::temporary_directory(&run, "base/rexxutil/SysFileTree"),
        super::launch::temporary_directory(&other, "base/rexxutil/SysFileTree")
    );
}

#[test]
fn a_child_refusing_on_the_inherited_stderr_leaves_the_run_ended_normally() {
    let run = scratch_run("child-refuses");
    let (process, tests) = crate_run_once(
        &root(),
        &run,
        "",
        "ChildRefuses",
        &BTreeSet::new(),
        Duration::from_secs(60),
    );
    assert_eq!(tests, ["TEST_A"]);
    assert!(
        String::from_utf8_lossy(&process.run.stderr).contains(REFUSAL),
        "the child's refusal is on the run's stderr: {:?}",
        String::from_utf8_lossy(&process.run.stderr)
    );
    assert_eq!(end_reason(&process, Duration::from_secs(60)), None);
    fs::remove_dir_all(run.parent().expect("a parent")).expect("cannot remove the run");

    let run = crate_run(&settings(), "ChildRefuses");
    assert_eq!(run.iterations, 1);
    assert!(run.blocked.is_empty(), "{:?}", run.blocked);
    assert_eq!(run.passed, names(&["TEST_A"]), "{run:#?}");
    assert!(run.ended_normally, "{run:#?}");
}

#[test]
fn a_command_a_test_leaves_running_is_killed_with_the_run() {
    let run = scratch_run("grandchild");
    let (process, tests) = crate_run_once(
        &root(),
        &run,
        "",
        "Grandchild",
        &BTreeSet::new(),
        Duration::from_secs(60),
    );
    assert_eq!(tests, ["TEST_A"]);
    assert_eq!(end_reason(&process, Duration::from_secs(60)), None);
    assert!(
        super::process_ownership::grandchild_ends_within(&run, Duration::from_secs(10)),
        "the command outlived the run"
    );
    fs::remove_dir_all(run.parent().expect("a parent")).expect("cannot remove the run");
}

#[test]
fn a_command_the_crate_side_runs_finds_its_rexx_and_rexxc() {
    let run = scratch_run("child-path");
    let (_, tests) = crate_run_once(
        &root(),
        &run,
        "",
        "ChildPath",
        &BTreeSet::new(),
        Duration::from_secs(60),
    );
    assert_eq!(tests, ["TEST_A"]);
    let beside = run.parent().expect("a parent");
    assert_eq!(
        fs::read_to_string(beside.join("rexx-path.txt")).expect("rexx's path"),
        format!("{}\n", interpreter_bin(&run).join("rexx").display())
    );
    assert_eq!(
        fs::read_to_string(beside.join("rexxc-path.txt")).expect("rexxc's path"),
        format!("{}\n", interpreter_bin(&run).join("rexxc").display())
    );
    fs::remove_dir_all(beside).expect("cannot remove the run");
}

#[test]
fn a_run_that_starts_no_test_after_an_earlier_one_did_is_not_blocked_at_load() {
    let run = crate_run(&settings(), "RefusedAfterFirst");
    assert_eq!(run.iterations, 2);
    assert_eq!(
        run.blocked,
        BTreeMap::from([("TEST_A".to_string(), REFUSAL.to_string())])
    );
    assert_eq!(run.blocked_at_load, None);
    assert_eq!(run.ended_before_a_test.as_deref(), Some(REFUSAL));
    assert!(!run.ended_normally);
}

#[test]
fn the_expected_set_follows_test_classes_through_the_file_as_the_framework_does() {
    let expected = expected_set_in(&root(), "", "Inherits");
    assert_eq!(
        expected,
        names(&[
            "TEST_BASE",
            "TEST_CHILD",
            "TEST_GRAND",
            "TEST_MIX",
            "TEST_MIXED"
        ])
    );
    let oracle = run_group_on_oracle_from(&root(), "", "Inherits", &BTreeSet::new());
    assert!(oracle.ended_normally);
    assert_eq!(oracle.started, expected);
    assert_eq!(oracle.passed, expected);
}

#[test]
fn the_expected_set_is_what_the_framework_starts_whatever_the_file_comments_or_quotes() {
    let expected = expected_set_in(&root(), "", "Enumerated");
    assert_eq!(
        expected,
        names(&[
            "TEST_AFTER_COMMENT",
            "TEST_ATTRIBUTE",
            "TEST_CONSTANT",
            "TEST_QUOTED NAME 1.5",
            "TEST_SINGLE"
        ])
    );
    let oracle = run_group_on_oracle_from(&root(), "", "Enumerated", &BTreeSet::new());
    assert!(oracle.ended_normally);
    assert_eq!(oracle.started, expected);
}

#[test]
fn the_relative_path_tests_pass_on_the_oracle_with_their_neighbours_copied() {
    for (dir, group, tests) in [
        (
            "base/bif",
            "STREAM",
            ["TEST_RELATIVE_FILE_EXISTS", "TEST_RELATIVE_FILE_EXISTS2"],
        ),
        (
            "base/class",
            "Stream",
            ["TEST_RELATIVE_EXISTS2", "TEST_RELATIVE_EXISTS3"],
        ),
    ] {
        let run = super::run_group_on_oracle(dir, group, &BTreeSet::new());
        assert!(run.ended_normally, "{group}");
        for test in tests {
            assert!(run.passed.contains(test), "{group} {test}");
        }
    }
}

/// The `*.cls` file names in `dir`.
fn class_files(dir: &std::path::Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .expect("a directory")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".cls"))
        .collect()
}

/// The crate side's `bin` holds the oracle `bin`'s class files but
/// [`super::WITHHELD_CLASS_FILES`], each of which the oracle has.
#[test]
fn the_crate_side_bin_holds_the_oracle_bins_class_files_and_no_other_binary() {
    let run = scratch_run("class-files");
    crate_run_once(
        &root(),
        &run,
        "",
        "ChildPath",
        &BTreeSet::new(),
        Duration::from_secs(60),
    );
    let bin = interpreter_bin(&run);
    let oracle_bin = super::oracle_root().join("bin");
    let mut lent = class_files(&oracle_bin);
    assert!(lent.contains("mime.cls"));
    for withheld in super::WITHHELD_CLASS_FILES {
        assert!(lent.remove(*withheld), "the oracle has no {withheld}");
    }
    assert_eq!(class_files(&bin), lent);
    let path = format!("{}:/usr/bin:/bin", bin.display());
    assert_eq!(check_path(&path, &bin), Ok(()));
    // A name the harness lays no binary under: `fs::copy` onto one of its hard links would
    // write through to cargo's binary.
    fs::copy(oracle_bin.join("rexximage"), bin.join("rexximage")).expect("an oracle binary");
    assert!(check_path(&path, &bin).is_err(), "an oracle ELF in the bin");
    fs::remove_file(bin.join("rexximage")).expect("remove the foreign binary");
    let name = correxxt_api::library_names::host_api_libraries().librexxapi;
    let forwarded = bin.join(name);
    fs::remove_file(&forwarded).expect("remove the staged forwarding library");
    fs::copy(oracle_bin.join("rexximage"), &forwarded).expect("a foreign companion");
    assert!(
        check_path(&path, &bin).is_err(),
        "a foreign ELF named {name}"
    );
    fs::remove_dir_all(run.parent().expect("a parent")).expect("cannot remove the run");
}

#[test]
fn the_crate_floor_is_read_from_its_variable() {
    assert_eq!(floor_from(None), Duration::from_secs(60));
    assert_eq!(floor_from(Some("5")), Duration::from_secs(5));
}

#[test]
fn discovery_finds_groups_at_every_depth_in_path_order() {
    let groups = discover_groups();
    for wanted in [
        ("", "SimpleTests"),
        ("base/bif", "C2X"),
        ("samples", "samples"),
    ] {
        assert!(
            groups.contains(&(wanted.0.to_string(), wanted.1.to_string())),
            "{wanted:?}"
        );
    }
    let paths: Vec<String> = groups
        .iter()
        .map(|(dir, group)| format!("{}.testGroup", super::group_path(dir, group)))
        .collect();
    let mut sorted = paths.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(paths, sorted);
}

#[test]
fn the_recorded_suite_revision_is_a_revision_number() {
    let recorded = fs::read_to_string(super::worktree().join(super::REVISION_FILE))
        .expect("the recorded suite revision");
    assert!(recorded.trim().parse::<u64>().is_ok(), "{recorded:?}");
}

/// A bounded diagnostic of the original group, with metadata traces added
/// only to a private source copy. Passing this does not close the queued flake.
#[test]
#[ignore = "bounded SysFileTree diagnosis, run explicitly with retained records"]
fn sysfiletree_group_retains_assertion_and_metadata_context() {
    let source = super::groups_root().join("base/rexxutil/SysFileTree.testGroup");
    let private = scratch_run("sysfiletree-diagnostic-source");
    fs::create_dir_all(&private).unwrap();
    let mut text = fs::read_to_string(source).unwrap();
    text = text.replace("  use strict arg line, typeT, typeS, file, message", "  use strict arg line, typeT, typeS, file, message\n  .error~say('SFT assert' message 'actual='line 'expected='file~absolutePath 'mtime='file~lastModified 'size='file~length 'cwd='directory() 'TZ='value('TZ', , 'ENVIRONMENT'))");
    text = text.replace("-- will run exactly once after all tests have finished", "  .error~say('SFT setup complete cwd='directory())\n  do f over allFiles\n    .error~say('SFT metadata' f~absolutePath f~lastModified f~length)\n  end\n\n-- will run exactly once after all tests have finished");
    text = text.replace("::method remove class\n  expose allFiles root current", "::method remove class\n  expose allFiles root current\n  .error~say('SFT teardown cwd='directory())");
    fs::write(private.join("SysFileTree.testGroup"), text).unwrap();
    let oracle = run_group_on_oracle_from(&private, "", "SysFileTree", &BTreeSet::new());
    let settings = CrateSettings {
        root: private.clone(),
        ..settings()
    };
    let ours = run_group_on_crate_within(
        &settings,
        "",
        "SysFileTree",
        &BTreeSet::new(),
        Duration::from_secs(60),
    );
    eprintln!("SysFileTree oracle={oracle:#?} crate={ours:#?}");
    assert!(oracle.failed.is_empty(), "{oracle:#?}");
    assert!(ours.failed.is_empty(), "{ours:#?}");
    assert!(oracle.passed.contains("TEST_TREE_DIRECTORY"), "{oracle:#?}");
    assert!(ours.passed.contains("TEST_TREE_DIRECTORY"), "{ours:#?}");
    fs::remove_dir_all(private.parent().unwrap()).unwrap();
}
