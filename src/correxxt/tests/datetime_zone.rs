//! `DATE` and `TIME` read the host's local zone, and the witness for that has
//! to pin the zone rather than the clock.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use support::oracle::{assert_finished, locate};

/// The address-space limit in KiB each run is under, which `bounded-run -v` sets.
const MEMORY_LIMIT_KIB: &str = "4194304";

/// The zones each probe is run under, with why each earns its place. Each says when its summer time
/// starts and ends, as the two sides can differ on a zone that doesn't
/// (`r[bif.time.deviation.292]`) and on a day that can't be read (`r[bif.time.zone]`).
const ZONES: &[&str] = &[
    "UTC",
    "Asia/Kolkata",
    "Etc/GMT+12",
    "America/New_York",
    // Rules with a summer time, without and with its offset and the hours of its changes.
    "CET-1CEST,M3.5.0,M10.5.0/3",
    "EST5EDT4,M3.2.0,M11.1.0",
    "<-02>2<-01>,M3.5.0/-1,M10.5.0/0",
];

/// One line per probe, each a program and what it is the witness for.
const PROBES: &[(&str, &str)] = &[
    ("say time('O')", "the clock's own zone offset"),
    (
        "say time('O','12:34:56','N')",
        "the offset ported onto a parsed input value",
    ),
    (
        "say time('O','3600000000','O')",
        "an input style that copies the current timestamp, reaching neither limb",
    ),
    (
        "say date('S','2026-08-04','I') time('S','12:34:56','N')",
        "the deterministic conversions, which must not move with the zone",
    ),
    (
        "say time('O','1','T') time('O','0','F') time('O','5','H') time('O','1:00pm','C')",
        "the offset on an input read from a date-bearing informat",
    ),
];

fn probe_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("datetime-zone");
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
    dir
}

/// This crate's three descriptors for `path` under `zone`, as a subprocess.
fn run_crate(path: &Path, zone: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(path)
        .env("TZ", zone)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "cannot run this crate on {} under TZ={zone}: {e}",
                path.display()
            )
        });
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

#[test]
fn date_and_time_read_the_same_zone_the_oracle_does() {
    let oracle = locate();
    let dir = probe_dir();
    let mut answers: Vec<(&str, &str, String)> = Vec::new();

    for (index, (source, subject)) in PROBES.iter().enumerate() {
        let program = dir.join(format!("probe{index}.rex"));
        fs::write(&program, format!("{source}\n"))
            .unwrap_or_else(|e| panic!("cannot write {}: {e}", program.display()));

        for zone in ZONES {
            let cpp = oracle.run_in(&program, &dir, &[("TZ", zone)]);
            assert_finished(
                &cpp,
                &format!("the oracle's run of `{source}` under TZ={zone}"),
            );
            assert_eq!(
                cpp.exit_code(),
                0,
                "the oracle's exit status for `{source}` under TZ={zone}: {:?}",
                String::from_utf8_lossy(&cpp.stderr)
            );
            let (stdout, stderr, exit_code) = run_crate(&program, zone);
            assert_eq!(
                (
                    String::from_utf8_lossy(&stdout).into_owned(),
                    String::from_utf8_lossy(&stderr).into_owned(),
                    exit_code
                ),
                (
                    String::from_utf8_lossy(&cpp.stdout).into_owned(),
                    String::from_utf8_lossy(&cpp.stderr).into_owned(),
                    0
                ),
                "`{source}` ({subject}) under TZ={zone}: this crate and the oracle differ"
            );
            answers.push((source, zone, String::from_utf8_lossy(&stdout).into_owned()));
        }
    }

    // **The comparison above passes for a crate that reads no zone at all**,
    // as long as the oracle reads none either -- and under `TZ=UTC` neither
    // does. So the run is only worth something if the answers actually moved
    // between zones, and that is asserted rather than assumed: without this a
    // machine with no time zone database would report every row matching and
    // look exactly like a machine where the feature works.
    let clock_offsets: Vec<&String> = answers
        .iter()
        .filter(|(source, _, _)| *source == PROBES[0].0)
        .map(|(_, _, answer)| answer)
        .collect();
    let distinct: std::collections::BTreeSet<&&String> = clock_offsets.iter().collect();
    assert!(
        distinct.len() > 1,
        "every zone answered the same offset {clock_offsets:?}, so this run cannot tell a crate \
         that reads the zone from one that ignores it"
    );

    // The deterministic conversions are the other half of the same argument:
    // they must be *insensitive* to the zone, or the fix reached further than
    // the clock and `corpus/builtin-probes.txt`'s two rows are no longer the
    // deterministic ones that file requires.
    let conversions: std::collections::BTreeSet<&String> = answers
        .iter()
        .filter(|(source, _, _)| *source == PROBES[3].0)
        .map(|(_, _, answer)| answer)
        .collect();
    assert_eq!(
        conversions.len(),
        1,
        "the fixed-input conversions moved with the zone: {conversions:?}. \
         `corpus/builtin-probes.txt` requires them to be deterministic"
    );
}

/// Midnight UTC on 1 January 2027, and how far apart the moments of
/// [`every_part_of_a_year_has_the_offset_the_oracle_gives_it`] are.
const YEAR_START: u64 = 1_798_761_600;
const STEP: u64 = 3_600;

/// The clock shows a zone at the moment of the run alone. The time stamp of a file shows it at any
/// moment, so this one reads the stamps of a year, in each of [`ZONES`].
#[test]
fn every_part_of_a_year_has_the_offset_the_oracle_gives_it() {
    let oracle = locate();
    let dir = empty_dir("year");
    let moments: Vec<u64> = (0..=365 * 24)
        .map(|step| YEAR_START + step * STEP)
        .collect();
    for moment in &moments {
        let file = fs::File::create(dir.join(moment.to_string())).expect("a file for a moment");
        file.set_modified(UNIX_EPOCH + Duration::from_secs(*moment))
            .expect("the file's time stamp");
    }
    let program = dir.join("year.rex");
    let source = format!(
        "numeric digits 12\ndo at = {YEAR_START} by {STEP} for {}\n\
         say at SysGetFileDateTime(at)\nend\n",
        moments.len()
    );
    fs::write(&program, source).expect("the program written");
    for zone in ZONES {
        let cpp = oracle.run_in(&program, &dir, &[("TZ", zone)]);
        assert_finished(&cpp, &format!("the oracle's run under TZ={zone}"));
        let out = Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(&program)
            .current_dir(&dir)
            .env("TZ", zone)
            .output()
            .unwrap_or_else(|e| panic!("cannot run this crate under TZ={zone}: {e}"));
        let ours = String::from_utf8_lossy(&out.stdout);
        let theirs = String::from_utf8_lossy(&cpp.stdout);
        assert_eq!(ours.lines().count(), moments.len(), "under TZ={zone}");
        let differ: Vec<_> = ours
            .lines()
            .zip(theirs.lines())
            .filter(|(ours, theirs)| ours != theirs)
            .collect();
        assert!(
            differ.is_empty() && ours == theirs,
            "{} moments differ under TZ={zone}, this crate first: {:?}",
            differ.len(),
            differ.iter().take(5).collect::<Vec<_>>()
        );
    }
}

/// The zones the file date and time witness is run under: one whose
/// daylight saving starts and ends at a European hour and one at a North
/// American hour, so each of the witness's transition lines falls inside a
/// skipped or repeated hour in one of them.
const FILE_ZONES: &[&str] = &["Europe/Zurich", "America/New_York"];

/// An empty directory for one side's run of the witness under `zone`.
fn empty_dir(name: &str) -> PathBuf {
    let dir = probe_dir().join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap_or_else(|e| panic!("cannot empty {}: {e}", dir.display()));
    }
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
    dir
}

/// `SysSetFileDateTime` and `SysGetFileDateTime` convert through the local
/// zone in both directions, so `corpus/lang/rexxutil_file_date_time.rex` is
/// run under each of [`FILE_ZONES`] on both sides, all three descriptors
/// compared.
#[test]
fn the_file_date_time_witness_reads_the_zone_the_oracle_does() {
    let oracle = locate();
    let witness = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/lang/rexxutil_file_date_time.rex")
        .canonicalize()
        .expect("the witness is in the corpus");
    let mut outputs = Vec::new();
    for zone in FILE_ZONES {
        let tag = zone.replace('/', "_");
        let cpp = oracle.run_in(
            &witness,
            &empty_dir(&format!("oracle-{tag}")),
            &[("TZ", zone)],
        );
        let out = Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(&witness)
            .current_dir(empty_dir(&format!("crate-{tag}")))
            .env("TZ", zone)
            .output()
            .unwrap_or_else(|e| panic!("cannot run this crate under TZ={zone}: {e}"));
        assert_finished(&cpp, &format!("the oracle's run under TZ={zone}"));
        assert_eq!(
            cpp.exit_code(),
            out.status.code().unwrap_or(-1),
            "exit status under TZ={zone}"
        );
        // The message text of an error report is not specified, so the error
        // lines of each side's stderr are cut to their code and subcode first.
        let cut = support::error_text::cut_error_texts;
        assert!(
            out.stdout == cpp.stdout,
            "stdout under TZ={zone}:\n{}\n---\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&cpp.stdout)
        );
        assert!(
            cut(&out.stderr) == cut(&cpp.stderr),
            "stderr under TZ={zone}:\n{}\n---\n{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&cpp.stderr)
        );
        outputs.push(out.stdout);
    }
    // Equal output in every zone would mean neither side read one.
    assert_ne!(
        outputs[0], outputs[1],
        "the witness printed the same in every zone, so this run cannot tell a crate that reads \
         the zone from one that ignores it"
    );
}

/// A named overlap probe restores both the presence and the value of TZ,
/// so subsequent ordinary file-date conversions keep their original zone.
#[test]
fn an_overlap_probe_restores_absent_empty_and_present_timezone_settings() {
    let witness =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/lang/rexxutil_file_date_time.rex");
    let text = fs::read_to_string(witness).unwrap();
    let routines = text
        .split_once("\ns: procedure expose f\n")
        .unwrap()
        .1
        .split_once("\nt: procedure expose")
        .unwrap()
        .0;
    let oracle = locate();
    for (name, setting, state) in [
        ("absent", ".nil", "absent []"),
        ("empty", "''", "present []"),
        (
            "present",
            "'America/New_York'",
            "present [America/New_York]",
        ),
    ] {
        let source = format!(
            "call value 'TZ', {setting}, 'ENVIRONMENT'\n\
            f = 'stamp.txt'\ncall lineout f, 'x'\ncall lineout f\n\
            call snapshot 'before'\n\
            call SysSetFileDateTime f, '2020-06-01', '12:34:56'\n\
            address system 'stat -c %Y' f with output stem before.\n\
            call overlap 'Europe/Zurich', '2020-10-25', '02:30:00', '1603585800 1603589400'\n\
            call snapshot 'after'\n\
            call SysSetFileDateTime f, '2020-06-01', '12:34:56'\n\
            address system 'stat -c %Y' f with output stem after.\n\
            say 'same ordinary epoch' (before.1 == after.1)\nexit\n\
            snapshot: procedure\n\
            address system 'if test \"${{TZ+x}}\" = x; then echo present; else echo absent; fi' with output stem state.\n\
            say arg(1) state.1 '['value('TZ', , 'ENVIRONMENT')']'\nreturn\n\
            s: procedure expose f\n{routines}"
        );
        let dir = empty_dir(&format!("restore-{name}"));
        let program = dir.join("restore.rex");
        fs::write(&program, source).unwrap();
        let cpp = oracle.run_in(&program, &empty_dir(&format!("restore-oracle-{name}")), &[]);
        let out = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
            .args(["-v", MEMORY_LIMIT_KIB, "-k", "2", "20"])
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .arg(&program)
            .current_dir(empty_dir(&format!("restore-crate-{name}")))
            .output()
            .unwrap();
        let out = support::bounded::ended_on_its_own(out, name);
        assert_finished(&cpp, &format!("{name}: the oracle's run"));
        assert_eq!(
            cpp.exit_code(),
            0,
            "{name}: {:?}",
            String::from_utf8_lossy(&cpp.stderr)
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "{name}: {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        let cut = support::error_text::cut_error_texts;
        assert_eq!(out.stdout, cpp.stdout, "{name}");
        assert_eq!(cut(&out.stderr), cut(&cpp.stderr), "{name}");
        let stdout = String::from_utf8_lossy(&out.stdout);
        eprintln!("{name} restoration: {stdout}");
        assert!(
            stdout.lines().any(|line| line == format!("before {state}")),
            "{stdout}"
        );
        assert!(
            stdout.lines().any(|line| line == format!("after {state}")),
            "{stdout}"
        );
        assert!(
            stdout.lines().any(|line| line == "same ordinary epoch 1"),
            "{stdout}"
        );
        assert!(
            stdout.lines().any(|line| line == "  valid overlap 1 1"),
            "{stdout}"
        );
    }
}
