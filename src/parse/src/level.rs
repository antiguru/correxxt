//! The level of the language that a program needs (env.invocation.rexxc.required-level).

use std::fmt;

/// A level of the language. A higher one is the greater.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum LanguageLevel {
    V6_05,
    V6_06,
    V6_07,
}

impl fmt::Display for LanguageLevel {
    /// The level as numbers, such as `6.05`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LanguageLevel::V6_05 => "6.05",
            LanguageLevel::V6_06 => "6.06",
            LanguageLevel::V6_07 => "6.07",
        })
    }
}

/// The built-in functions that need more than the lowest level: the name, the level
/// and the least number of arguments with which a call needs it.
const BUILTINS: [(&[u8], LanguageLevel, usize); 5] = [
    (b"GC", LanguageLevel::V6_06, 0),
    (b"BEEP", LanguageLevel::V6_07, 0),
    (b"DIRECTORY", LanguageLevel::V6_07, 0),
    (b"FILESPEC", LanguageLevel::V6_07, 0),
    (b"ERRORTEXT", LanguageLevel::V6_07, 2),
];

/// Collects the level that a program needs, body by body.
///
/// It is small and `Copy`, so that a copy keeps what was collected up to a place in the
/// program that the parser goes back to.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct RequiredLevel {
    /// The level that everything but the calls by symbol of this body needs.
    level: LanguageLevel,
    /// Which of [`BUILTINS`] this body calls by symbol, in a way that needs their level
    /// unless a label takes the call.
    by_symbol: [bool; BUILTINS.len()],
}

impl Default for RequiredLevel {
    fn default() -> Self {
        RequiredLevel {
            level: LanguageLevel::V6_05,
            by_symbol: [false; BUILTINS.len()],
        }
    }
}

impl RequiredLevel {
    /// Notes something that needs `level`.
    pub fn raise(&mut self, level: LanguageLevel) {
        self.level = self.level.max(level);
    }

    /// Notes a call by symbol of `name`, in upper case, with `arguments` arguments up to
    /// the last one given. CALL ON counts as one with none.
    pub fn call_by_symbol(&mut self, name: &[u8], arguments: usize) {
        if let Some(builtin) = needing(name, arguments) {
            self.by_symbol[builtin] = true;
        }
    }

    /// Notes a call by string of `name`, as it is written, with `arguments` arguments up
    /// to the last one given.
    pub fn call_by_string(&mut self, name: &[u8], arguments: usize) {
        if let Some(builtin) = needing(name, arguments) {
            self.raise(BUILTINS[builtin].1);
        }
    }

    /// Ends a body, in which `has_label` tells whether there is a label of a name. It is
    /// asked only about names that matter for the level.
    pub fn end_body(&mut self, has_label: impl Fn(&[u8]) -> bool) {
        for (called, (name, level, _)) in self.by_symbol.into_iter().zip(BUILTINS) {
            if called && !has_label(name) {
                self.raise(level);
            }
        }
        self.by_symbol = Default::default();
    }

    /// The level that is needed by all that was noted, where no label takes a call of the
    /// body that hasn't ended yet.
    pub fn level(&self) -> LanguageLevel {
        let mut all = *self;
        all.end_body(|_| false);
        all.level
    }
}

/// The place in [`BUILTINS`] of the function that a call of `name` with `arguments`
/// arguments reaches, if the call needs a level.
fn needing(name: &[u8], arguments: usize) -> Option<usize> {
    BUILTINS
        .iter()
        .position(|&(builtin, _, least)| builtin == name && arguments >= least)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_takes_a_call_by_symbol_and_no_other() {
        let mut required = RequiredLevel::default();
        required.call_by_symbol(b"BEEP", 0);
        required.call_by_symbol(b"GC", 0);
        assert_eq!(required.level(), LanguageLevel::V6_07);
        required.end_body(|name| name == b"BEEP");
        assert_eq!(required.level(), LanguageLevel::V6_06);
        required.call_by_string(b"BEEP", 0);
        required.end_body(|name| name == b"BEEP");
        assert_eq!(required.level(), LanguageLevel::V6_07);
    }

    #[test]
    fn a_label_takes_calls_of_its_own_body_only() {
        let mut required = RequiredLevel::default();
        required.call_by_symbol(b"GC", 0);
        required.end_body(|_| true);
        assert_eq!(required.level(), LanguageLevel::V6_05);
        required.call_by_symbol(b"GC", 0);
        required.end_body(|_| false);
        assert_eq!(required.level(), LanguageLevel::V6_06);
    }

    #[test]
    fn names_count_as_they_are_written_and_errortext_from_its_second_argument() {
        let mut required = RequiredLevel::default();
        required.call_by_string(b"gc", 0);
        required.call_by_symbol(b"ERRORTEXT", 1);
        required.call_by_string(b"ERRORTEXT", 1);
        assert_eq!(required.level(), LanguageLevel::V6_05);
        required.call_by_symbol(b"ERRORTEXT", 2);
        assert_eq!(required.level(), LanguageLevel::V6_07);
    }

    #[test]
    fn a_level_is_raised_and_never_lowered() {
        let mut required = RequiredLevel::default();
        assert_eq!(required.level().to_string(), "6.05");
        required.raise(LanguageLevel::V6_07);
        required.raise(LanguageLevel::V6_06);
        assert_eq!(required.level().to_string(), "6.07");
    }
}
