//! `::OPTIONS`: what a file's directives leave on its own package.

use correxxt_cast::CastFrom;
use correxxt_num::{Form, Settings, SettingsError};
use correxxt_parse::{ConditionOption, OptionsForm, PackageOption};

use crate::error::{Failure, Raised};
use crate::loaded::ReadAs;
use crate::plan::Package;
use crate::trace::{TraceMode, mode_from_setting};
use crate::{Interp, ProgramId};
use correxxt_core::ObjRef;

const ESCALATABLE: [&[u8]; 6] = [
    b"ERROR",
    b"FAILURE",
    b"LOSTDIGITS",
    b"NOSTRING",
    b"NOTREADY",
    b"NOVALUE",
];

/// The settings one file's `::OPTIONS` directives accumulate.
#[derive(Clone, Debug, Default)]
pub(crate) struct PackageOptions {
    /// `DIGITS`, `FUZZ` and `FORM`: the numeric settings every activation of
    /// this package's code starts from, and the defaults a bare `NUMERIC
    /// DIGITS`/`FUZZ`/`FORM` resets to.
    pub(crate) numeric: Settings,
    /// `TRACE`, or `None` for a package that named none. `None` is not
    /// `TraceMode::NORMAL`: a package that says nothing leaves the
    /// activation's own starting mode alone.
    pub(crate) trace: Option<TraceMode>,
    /// `NUMERIC INHERIT`, which makes a `::ROUTINE` or `::METHOD` start from
    /// the numeric settings in force at the call site instead of from
    /// [`PackageOptions::numeric`].
    pub(crate) numeric_inherit: bool,
    /// Which of [`ESCALATABLE`] this package raises as a SYNTAX error, which
    /// every activation of its code starts from and can then turn off.
    pub(crate) syntax: ConditionSyntax,
    /// `NOPROLOG`, stored negated so that a package naming no `::OPTIONS` has
    /// its prologue run, which the prologue run reads.
    pub(crate) suppress_prolog: bool,
    /// Which options a `::OPTIONS` directive named, as opposed to which are
    /// in force, which `Package~options('X')` renders and which the
    /// class-level override mechanism consults before it writes.
    explicit: Explicit,
}

/// The `::OPTIONS` subkeywords a package's directives actually named, in the
/// order `Package~options` writes them.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
struct Explicit {
    named: [bool; EXPLICIT_WORDS.len()],
}

/// The subkeyword each [`Explicit`] flag stands for, in rendering order.
const EXPLICIT_WORDS: [&str; 13] = [
    "DIGITS",
    "FORM",
    "FUZZ",
    "NUMERIC",
    "ERROR",
    "FAILURE",
    "LOSTDIGITS",
    "NOSTRING",
    "NOTREADY",
    "NOVALUE",
    "NOPROLOG",
    "PROLOG",
    "TRACE",
];

impl Explicit {
    /// Whether the directives named `word`, an [`EXPLICIT_WORDS`] entry.
    fn named(self, word: &str) -> bool {
        EXPLICIT_WORDS
            .iter()
            .position(|candidate| *candidate == word)
            .is_some_and(|which| self.named[which])
    }

    /// The blank-delimited subkeyword list, empty for a package whose
    /// directives named none: a file with no `::OPTIONS` renders the null
    /// string.
    fn to_text(self) -> Vec<u8> {
        let named: Vec<&str> = EXPLICIT_WORDS
            .iter()
            .zip(self.named)
            .filter(|(_, named)| *named)
            .map(|(word, _)| *word)
            .collect();
        named.join(" ").into_bytes()
    }
}

/// Which conditions one activation raises as a SYNTAX error rather than as a
/// condition.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct ConditionSyntax {
    escalated: [bool; 6],
}

impl ConditionSyntax {
    /// `::OPTIONS <which> SYNTAX`/`CONDITION`, with `ALL` writing all six.
    fn set(&mut self, which: ConditionOption, syntax: bool) {
        match which {
            ConditionOption::All => self.escalated = [syntax; 6],
            ConditionOption::Error => self.escalated[0] = syntax,
            ConditionOption::Failure => self.escalated[1] = syntax,
            ConditionOption::LostDigits => self.escalated[2] = syntax,
            ConditionOption::NoString => self.escalated[3] = syntax,
            ConditionOption::NotReady => self.escalated[4] = syntax,
            ConditionOption::NoValue => self.escalated[5] = syntax,
        }
    }

    /// Whether an untrapped `condition` is a SYNTAX error here.
    pub(crate) fn raises(self, condition: &[u8]) -> bool {
        ESCALATABLE
            .iter()
            .position(|name| *name == condition)
            .is_some_and(|which| self.escalated[which])
    }

    /// `SIGNAL ON`/`OFF` and `CALL ON`/`OFF` of `condition`, each of which
    /// turns off the escalation the package asked for -- for the named
    /// condition, or for all six when the name is `ANY`.
    pub(crate) fn disable_for(&mut self, condition: &[u8], signal: bool, novalue_trapped: bool) {
        let any = condition == b"ANY";
        let names = |name: &[u8]| any || condition == name;
        if signal && names(b"NOVALUE") && !novalue_trapped {
            self.escalated[5] = false;
        }
        if names(b"ERROR") {
            self.escalated[0] = false;
        }
        if names(b"FAILURE") {
            self.escalated[1] = false;
        }
        if signal && names(b"LOSTDIGITS") {
            self.escalated[2] = false;
        }
        if signal && names(b"NOSTRING") {
            self.escalated[3] = false;
        }
        if names(b"NOTREADY") {
            self.escalated[4] = false;
        }
    }
}

impl PackageOptions {
    /// Folds one `::OPTIONS` option into these settings.
    pub(crate) fn apply(&mut self, option: &PackageOption) -> Result<(), SettingsError> {
        let mut names = |word: &str| {
            let which = EXPLICIT_WORDS
                .iter()
                .position(|candidate| *candidate == word)
                .expect("every name passed here is an EXPLICIT_WORDS entry");
            self.explicit.named[which] = true;
            // `PROLOG` and `NOPROLOG` clear each other: the directive parser
            // keeps one of the two flags.
            let other = match word {
                "PROLOG" => Some("NOPROLOG"),
                "NOPROLOG" => Some("PROLOG"),
                _ => None,
            };
            if let Some(other) = other
                && let Some(other) = EXPLICIT_WORDS
                    .iter()
                    .position(|candidate| *candidate == other)
            {
                self.explicit.named[other] = false;
            }
        };
        match option {
            PackageOption::Digits(_) => names("DIGITS"),
            PackageOption::Fuzz(_) => names("FUZZ"),
            PackageOption::Form(_) => names("FORM"),
            PackageOption::Trace(_) => names("TRACE"),
            PackageOption::Condition { which, .. } => match which {
                ConditionOption::All => {
                    for name in ESCALATABLE {
                        names(&String::from_utf8_lossy(name));
                    }
                }
                ConditionOption::Error => names("ERROR"),
                ConditionOption::Failure => names("FAILURE"),
                ConditionOption::LostDigits => names("LOSTDIGITS"),
                ConditionOption::NoString => names("NOSTRING"),
                ConditionOption::NotReady => names("NOTREADY"),
                ConditionOption::NoValue => names("NOVALUE"),
            },
            PackageOption::Prolog(enabled) => names(if *enabled { "PROLOG" } else { "NOPROLOG" }),
            PackageOption::NumericInherit(_) => names("NUMERIC"),
        }
        match option {
            PackageOption::Digits(digits) => self.numeric.set_digits(u64::cast_from(*digits))?,
            PackageOption::Fuzz(fuzz) => self.numeric.set_fuzz(u64::cast_from(*fuzz))?,
            PackageOption::Form(form) => self.numeric.set_form(match form {
                OptionsForm::Scientific => Form::Scientific,
                OptionsForm::Engineering => Form::Engineering,
            }),
            PackageOption::Trace(setting) => {
                self.trace = Some(
                    mode_from_setting(setting)
                        .expect("correxxt-parse's check_trace_setting already validated this byte"),
                );
            }
            PackageOption::Condition { which, syntax } => self.syntax.set(*which, *syntax),
            PackageOption::Prolog(enabled) => self.suppress_prolog = !*enabled,
            PackageOption::NumericInherit(inherit) => self.numeric_inherit = *inherit,
        }
        Ok(())
    }

    /// Whether `NOSTRING` is one of the escalated ones, which
    /// `Interp::install_directives` asks in order to arm the required-string
    /// protocol.
    pub(crate) fn escalates_nostring(&self) -> bool {
        self.syntax.raises(b"NOSTRING")
    }

    /// Whether `LOSTDIGITS` is one of them, which `Interp::install_directives`
    /// asks in order to arm the arithmetic path's own gate.
    pub(crate) fn escalates_lostdigits(&self) -> bool {
        self.syntax.raises(b"LOSTDIGITS")
    }

    /// Whether the trace setting announces each body of the package with `>I>`.
    pub(crate) fn traces_entries(&self) -> bool {
        self.trace.is_some_and(|trace| trace.labels)
    }

    /// These settings as an `::OPTIONS` directive (`class.package.options`), with `trace` as the
    /// setting of TRACE.
    pub(crate) fn to_options_string(&self, trace: Option<TraceMode>) -> Vec<u8> {
        // Every option with its longest value, and numbers of twenty digits, take less.
        let mut out = String::with_capacity(320);
        for part in [
            "::OPTIONS DIGITS ",
            &self.numeric.digits().to_string(),
            " FORM ",
            self.form_word(),
            " FUZZ ",
            &self.numeric.fuzz().to_string(),
            " NUMERIC ",
            self.numeric_word(),
            " ",
        ] {
            out.push_str(part);
        }
        self.write_conditions(&mut out);
        for part in [" ", self.prolog_word(), " TRACE ", trace_word(trace)] {
            out.push_str(part);
        }
        out.into_bytes()
    }

    /// What `options(name)` answers for `which` (`class.package.options.names`,
    /// `class.package.options.special`), with `trace` as the setting of TRACE.
    pub(crate) fn value_of(&self, which: OptionName, trace: Option<TraceMode>) -> Vec<u8> {
        let word = match which {
            OptionName::All => {
                let mut out = String::new();
                self.write_conditions(&mut out);
                return out.into_bytes();
            }
            OptionName::Digits => return self.numeric.digits().to_string().into_bytes(),
            OptionName::Fuzz => return self.numeric.fuzz().to_string().into_bytes(),
            OptionName::Initial | OptionName::Reset | OptionName::SetOptions => {
                return self.to_options_string(trace);
            }
            OptionName::Explicit => return self.explicit.to_text(),
            OptionName::Condition(index) => condition_word(self.syntax.escalated[index]),
            OptionName::Form => self.form_word(),
            OptionName::NumericInherit => self.numeric_word(),
            OptionName::Prolog => self.prolog_word(),
            OptionName::Trace => trace_word(trace),
        };
        word.as_bytes().to_vec()
    }

    /// Changes the setting `which` to the value that begins with `letter`, for the settings whose value
    /// is a word (`class.package.options.settings`), but not TRACE. `Err` is the list of values that
    /// the message of 93.914 names, such as `"N[oprolog] or P[rolog]"`.
    pub(crate) fn set_by_letter(
        &mut self,
        which: OptionName,
        letter: u8,
    ) -> Result<(), &'static str> {
        /// Whether `letter` begins `yes`, or `Err` where it doesn't begin `no` either.
        fn chosen(letter: u8, yes: u8, no: u8, list: &'static str) -> Result<bool, &'static str> {
            let letter = letter.to_ascii_uppercase();
            if letter == yes {
                Ok(true)
            } else if letter == no {
                Ok(false)
            } else {
                Err(list)
            }
        }
        const CONDITION_VALUES: &str = "\"C[ondition] or S[yntax]\"";
        match which {
            OptionName::All => {
                self.syntax.escalated = [chosen(letter, b'S', b'C', CONDITION_VALUES)?; 6];
            }
            OptionName::Condition(index) => {
                self.syntax.escalated[index] = chosen(letter, b'S', b'C', CONDITION_VALUES)?;
            }
            OptionName::Form => {
                let engineering = chosen(letter, b'E', b'S', "\"E[ngineering] or S[cientific]\"")?;
                self.numeric.set_form(if engineering {
                    Form::Engineering
                } else {
                    Form::Scientific
                });
            }
            OptionName::NumericInherit => {
                self.numeric_inherit = chosen(letter, b'I', b'N', "\"I[nherit] or N[oInherit]\"")?;
            }
            OptionName::Prolog => {
                self.suppress_prolog = chosen(letter, b'N', b'P', "\"N[oprolog] or P[rolog]\"")?;
            }
            // The other options have no value that a letter chooses.
            OptionName::Digits
            | OptionName::Fuzz
            | OptionName::Trace
            | OptionName::Initial
            | OptionName::Reset
            | OptionName::SetOptions
            | OptionName::Explicit => return Err("\"\""),
        }
        Ok(())
    }

    fn form_word(&self) -> &'static str {
        match self.numeric.form() {
            Form::Scientific => "SCIENTIFIC",
            Form::Engineering => "ENGINEERING",
        }
    }

    fn numeric_word(&self) -> &'static str {
        if self.numeric_inherit {
            "INHERIT"
        } else {
            "NOINHERIT"
        }
    }

    fn prolog_word(&self) -> &'static str {
        if self.suppress_prolog {
            "NOPROLOG"
        } else {
            "PROLOG"
        }
    }

    /// Appends each condition with its value, in the order of [`ESCALATABLE`].
    fn write_conditions(&self, out: &mut String) {
        for (index, (name, syntax)) in ESCALATABLE.iter().zip(self.syntax.escalated).enumerate() {
            if index > 0 {
                out.push(' ');
            }
            out.push_str(&String::from_utf8_lossy(name));
            out.push(' ');
            out.push_str(condition_word(syntax));
        }
    }

    /// The package-settings override: every setting this package's own
    /// `::OPTIONS` did not name, taken from `defaults`. Only `PROLOG` guards
    /// the prologue setting: a package naming `NOPROLOG` takes it too, as one
    /// flag is read.
    pub(crate) fn take_defaults(&mut self, defaults: &PackageOptions) {
        let named = |word: &str| self.explicit.named(word);
        let pick = |word: &str, own: u64, other: u64| if named(word) { own } else { other };
        let digits = pick("DIGITS", self.numeric.digits(), defaults.numeric.digits());
        let fuzz = pick("FUZZ", self.numeric.fuzz(), defaults.numeric.fuzz());
        let form = if named("FORM") {
            self.numeric.form()
        } else {
            defaults.numeric.form()
        };
        let inherit = named("NUMERIC");
        let prolog = named("PROLOG");
        let trace = named("TRACE");
        let conditions: Vec<bool> = ESCALATABLE
            .iter()
            .map(|name| named(&String::from_utf8_lossy(name)))
            .collect();
        self.numeric = Settings::from_parts(digits, fuzz, form);
        if !inherit {
            self.numeric_inherit = defaults.numeric_inherit;
        }
        for (which, named) in conditions.into_iter().enumerate() {
            if !named {
                self.syntax.escalated[which] = defaults.syntax.escalated[which];
            }
        }
        if !prolog {
            self.suppress_prolog = defaults.suppress_prolog;
        }
        if !trace {
            self.trace = defaults.trace;
        }
    }

    pub(crate) fn take_settings(&mut self, settings: &PackageOptions) {
        *self = PackageOptions {
            explicit: self.explicit,
            ..settings.clone()
        };
    }
}

fn condition_word(syntax: bool) -> &'static str {
    if syntax { "SYNTAX" } else { "CONDITION" }
}

/// The name of a setting of TRACE (`class.package.options`). A question mark isn't part of it.
fn trace_word(trace: Option<TraceMode>) -> &'static str {
    match trace.map(|mode| mode.letter) {
        Some(b'A') => "ALL",
        Some(b'C') => "COMMANDS",
        Some(b'E') => "ERROR",
        Some(b'F') => "FAILURE",
        Some(b'I') => "INTERMEDIATES",
        Some(b'L') => "LABELS",
        Some(b'N') => "NORMAL",
        Some(b'O') => "OFF",
        Some(b'R') => "RESULTS",
        Some(_) | None => "?n/a?",
    }
}

/// One `Package~options` option name, by the letters `Package~options`
/// switches on.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum OptionName {
    /// `A[ll]`, which only a write accepts.
    All,
    Digits,
    /// One of [`ESCALATABLE`], by its index there.
    Condition(usize),
    Form,
    Fuzz,
    Initial,
    /// `NU[meric]`.
    NumericInherit,
    Prolog,
    Reset,
    SetOptions,
    Trace,
    /// `X`, the options the package's directives named.
    Explicit,
}

impl OptionName {
    /// The option that `name` names (`class.package.options.names`), or `None` where there is none.
    pub(crate) fn parse(name: &[u8]) -> Option<OptionName> {
        let letter = |at: usize| name.get(at).map_or(0, u8::to_ascii_uppercase);
        Some(match (letter(0), letter(1), letter(2)) {
            (b'A', ..) => OptionName::All,
            (b'D', ..) => OptionName::Digits,
            (b'E', ..) => OptionName::Condition(0),
            (b'F', b'A', _) => OptionName::Condition(1),
            (b'F', b'O', _) => OptionName::Form,
            (b'F', b'U', _) => OptionName::Fuzz,
            (b'I', ..) => OptionName::Initial,
            (b'L', ..) => OptionName::Condition(2),
            (b'N', b'O', b'S') => OptionName::Condition(3),
            (b'N', b'O', b'T') => OptionName::Condition(4),
            (b'N', b'O', b'V') => OptionName::Condition(5),
            (b'N', b'U', _) => OptionName::NumericInherit,
            (b'P', ..) => OptionName::Prolog,
            (b'R', ..) => OptionName::Reset,
            (b'S', ..) => OptionName::SetOptions,
            (b'T', ..) => OptionName::Trace,
            (b'X', ..) => OptionName::Explicit,
            _ => return None,
        })
    }
}

#[derive(Default)]
pub(crate) struct OptionWrites {
    pub(crate) defaults: PackageOptions,
    pub(crate) count: i64,
}

impl Interp {
    /// `package`'s settings for a change, whose first change enters what
    /// `~options('I')` answers from then on.
    pub(crate) fn package_settings_mut(&mut self, package: ObjRef) -> &mut PackageOptions {
        self.options_armed = true;
        let data = self
            .package_data_mut(package)
            .expect("a package object holds package fields");
        let settings = data.options.get_or_insert_default();
        data.initial_options.get_or_insert_with(|| settings.clone());
        settings
    }

    /// The latches `Interp::install_directives` arms for an escalated
    /// `NOSTRING` or `LOSTDIGITS`, armed for a change that escalates one, and
    /// the one for a trace setting that announces bodies.
    pub(crate) fn arm_option_latches(&mut self, package: ObjRef) {
        let Some(settings) = self
            .package_data(package)
            .and_then(|data| data.options.as_ref())
        else {
            return;
        };
        let (nostring, lostdigits, entries) = (
            settings.escalates_nostring(),
            settings.escalates_lostdigits(),
            settings.traces_entries(),
        );
        self.reqstr_armed |= nostring;
        self.lostdigits_armed |= lostdigits;
        self.package_entries_traced |= entries;
    }

    /// The package-settings override, which every compile of a package runs
    /// and an `INTERPRET` does not. A restored program is not compiled, so it
    /// neither takes the defaults nor spends a count: `rexx -o
    /// "digits 5"` on an image answers 9, and a source it requires 5.
    pub(crate) fn override_package_settings(&mut self, id: ProgramId) -> Result<(), Failure> {
        if self.option_writes.count == 0
            || self
                .programs
                .get(id)
                .is_some_and(|program| !program.source.is_traceable())
        {
            return Ok(());
        }
        // No latch to arm: the defaults are an `::OPTIONS` directive's,
        // whose own install armed any they escalate.
        let defaults = self.option_writes.defaults.clone();
        let package = self.package_object(Package::Program(id))?;
        self.package_settings_mut(package).take_defaults(&defaults);
        self.option_writes.count = self.option_writes.count.wrapping_sub(1);
        Ok(())
    }

    /// The settings `text`, a single `::OPTIONS` directive, gives a routine
    /// compiled from it. That compile is a package's like any other, so it
    /// takes the override too.
    pub(crate) fn settings_from_directive(
        &mut self,
        text: &[u8],
    ) -> Result<PackageOptions, Failure> {
        let mut colon = false;
        for &byte in text.iter().take_while(|byte| **byte != 0) {
            if matches!(byte, b' ' | b'\t') {
                continue;
            }
            if !colon {
                if byte != b':' {
                    return Err(Raised::argument_not_options_directive(2, text).into());
                }
                colon = true;
                continue;
            }
            let hint = match byte {
                b';' => "\";\" (end of clause)",
                b'\r' => "CR",
                b'\n' => "LF",
                _ => continue,
            };
            return Err(
                Raised::argument_must_not_contain(2, "a semicolon, CR, or LF", hint).into(),
            );
        }
        let name = b"PackageSettingsFromOptionsDirectiveString";
        let parsed = self.parse_file(text.to_vec(), name, ReadAs::executable(name, true))?;
        let mut compiled = None;
        self.install_executable(parsed, true, None, false, |_, id| compiled = Some(id))?;
        Ok(compiled
            .and_then(|id| self.program_data(id)?.options.clone())
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod settings_tests;

#[cfg(test)]
mod tests {
    use super::{ConditionSyntax, ESCALATABLE, PackageOptions};
    use correxxt_parse::{ConditionOption, PackageOption};

    /// `ALL` writes every one of the six and nothing outside them, asserted
    /// over [`ESCALATABLE`] rather than over a list written here -- a name
    /// added to that array with no arm in `ConditionSyntax::set` fails this
    /// instead of passing unnoticed.
    #[test]
    fn all_writes_every_escalatable_condition_and_no_other_name() {
        let mut options = PackageOptions::default();
        for name in ESCALATABLE {
            assert!(
                !options.syntax.raises(name),
                "a fresh package escalates {}",
                String::from_utf8_lossy(name)
            );
        }
        options
            .apply(&PackageOption::Condition {
                which: ConditionOption::All,
                syntax: true,
            })
            .expect("a condition option makes no numeric check");
        for name in ESCALATABLE {
            assert!(
                options.syntax.raises(name),
                "`::OPTIONS ALL SYNTAX` left {} unescalated",
                String::from_utf8_lossy(name)
            );
        }
        for name in [b"HALT".as_slice(), b"SYNTAX", b"USER MINE", b""] {
            assert!(
                !options.syntax.raises(name),
                "`::OPTIONS ALL SYNTAX` escalated {}, which has no `::OPTIONS` spelling",
                String::from_utf8_lossy(name)
            );
        }
    }

    /// Each of the six is written on its own, and writing one leaves the
    /// other five where they were. Without this an `apply` that indexed one
    /// slot for two conditions would still pass the `ALL` test above.
    #[test]
    fn each_condition_option_writes_only_its_own_slot() {
        for (which, name) in each_condition() {
            let mut options = PackageOptions::default();
            options
                .apply(&PackageOption::Condition {
                    which,
                    syntax: true,
                })
                .expect("a condition option makes no numeric check");
            for other in ESCALATABLE {
                assert_eq!(
                    options.syntax.raises(other),
                    other == name,
                    "setting {} moved {}",
                    String::from_utf8_lossy(name),
                    String::from_utf8_lossy(other)
                );
            }
        }
    }

    /// `SIGNAL ON <c>` turns off exactly `<c>`'s escalation and `SIGNAL ON
    /// ANY` turns off all six, while the `CALL` forms leave the three
    /// conditions no `CALL ON` can resume from.
    #[test]
    fn a_trap_clause_disables_the_escalation_its_own_condition_asked_for() {
        let uncallable = [b"LOSTDIGITS".as_slice(), b"NOSTRING", b"NOVALUE"];
        for (_, name) in each_condition() {
            for (spelling, signal) in [(b"ANY".as_slice(), true), (name, true), (b"ANY", false)] {
                let mut syntax = all_escalated();
                syntax.disable_for(spelling, signal, false);
                for other in ESCALATABLE {
                    let cleared = (spelling == b"ANY" || other == name)
                        && (signal || !uncallable.contains(&other));
                    assert_eq!(
                        syntax.raises(other),
                        !cleared,
                        "{} {} left {} wrong",
                        if signal { "SIGNAL ON" } else { "CALL ON" },
                        String::from_utf8_lossy(spelling),
                        String::from_utf8_lossy(other)
                    );
                }
            }
        }
    }

    #[test]
    fn a_remaining_novalue_trap_keeps_that_one_escalation() {
        let mut syntax = all_escalated();
        syntax.disable_for(b"NOVALUE", true, true);
        assert!(
            syntax.raises(b"NOVALUE"),
            "a `NOVALUE` trap left in the table did not keep the escalation"
        );
        let mut syntax = all_escalated();
        syntax.disable_for(b"NOVALUE", true, false);
        assert!(
            !syntax.raises(b"NOVALUE"),
            "with no trap left the escalation must go"
        );
    }

    /// The six, paired with the name [`ESCALATABLE`] holds for each.
    fn each_condition() -> [(ConditionOption, &'static [u8]); 6] {
        [
            (ConditionOption::Error, b"ERROR".as_slice()),
            (ConditionOption::Failure, b"FAILURE"),
            (ConditionOption::LostDigits, b"LOSTDIGITS"),
            (ConditionOption::NoString, b"NOSTRING"),
            (ConditionOption::NotReady, b"NOTREADY"),
            (ConditionOption::NoValue, b"NOVALUE"),
        ]
    }

    /// `::OPTIONS ALL SYNTAX`, as a starting point for the clearing tests.
    fn all_escalated() -> ConditionSyntax {
        let mut options = PackageOptions::default();
        options
            .apply(&PackageOption::Condition {
                which: ConditionOption::All,
                syntax: true,
            })
            .expect("a condition option makes no numeric check");
        options.syntax
    }
}
