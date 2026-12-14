//! The RxRegExp engine on arbitrary bytes: the input up to its first NUL is
//! the pattern (the engine reads no further), the rest is the subject.
//! `exercise` panics on an answer out of range, matchers that disagree, or a
//! pass that does more than linear work.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let split = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    let (pattern, subject) = data.split_at(split);
    correxxt::exercise_regexp(pattern, subject.get(1..).unwrap_or_default());
});
