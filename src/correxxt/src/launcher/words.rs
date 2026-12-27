//! The words that follow the names of the commands `rexx` and `rexxc`, and what they ask for
//! (`env.invocation.forms`, `env.invocation.rexxc.words`).

/// What the words after `rexx` ask for.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// The usage text.
    Usage,
    /// The help text.
    Help,
    /// The version banner.
    Version,
    /// To run a program.
    Run(Run),
}

/// A program and what the words hand it.
#[derive(Debug, PartialEq, Eq)]
pub struct Run {
    /// The program.
    pub program: Program,
    /// The words that are its arguments.
    pub arguments: Vec<Vec<u8>>,
    /// The index of the first of them in `.syscargs` (`env.invocation.syscargs`), for a program in
    /// a file.
    pub first_index: usize,
    /// What `-o` gives, for a program in a file.
    pub options: Option<Options>,
    /// Whether `-u` is among the option words.
    pub unbuffered: bool,
}

/// Where the text of a program is.
#[derive(Debug, PartialEq, Eq)]
pub enum Program {
    /// In the file with this name.
    File(Vec<u8>),
    /// In the word after `-e`, which this is.
    Text(Vec<u8>),
}

/// The string of `-o` (`env.invocation.optstring`).
#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    /// The `::OPTIONS` directive that it is read as.
    pub directive: Vec<u8>,
    /// Whether every program of the run takes it, as with `-od`, or the first one alone.
    pub every_program: bool,
}

/// What the words after `rexxc` ask for.
#[derive(Debug, PartialEq, Eq)]
pub struct Compile {
    /// The name of the program.
    pub program: Vec<u8>,
    /// The name of the output file. `None` only checks the program.
    pub output: Option<Vec<u8>>,
    /// Whether the flag `s` leaves out the banner.
    pub silent: bool,
    /// Whether the flag `e` asks for the encoded form.
    pub encode: bool,
}

/// Why `rexxc` does nothing with its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// There are none.
    NoWords,
    /// They are in error.
    Incorrect,
}

/// Reads the words after `rexx` (`env.invocation.words` and the rules after it).
pub fn read(words: &[Vec<u8>]) -> Command {
    let mut options = None;
    let mut unbuffered = false;
    let mut help = false;
    let mut at = 0;
    while let Some(word) = words.get(at) {
        // How many words stand before the arguments when this one is the last of them.
        at += 1;
        if !is_dashed(word) {
            return Command::Run(Run {
                program: Program::File(word.clone()),
                arguments: words[at..].to_vec(),
                first_index: at,
                options,
                unbuffered,
            });
        }
        match letter(word) {
            // `env.invocation.version`
            Some(b'v') => return Command::Version,
            // `env.invocation.unbuffered`
            Some(b'u') => unbuffered = true,
            // `env.invocation.help`
            Some(b'h') => help = true,
            Some(b'-') if word.as_slice() == b"--help" => help = true,
            // `env.invocation.expression`
            Some(b'e') => {
                let Some(text) = words.get(at) else {
                    return Command::Usage;
                };
                at += 1;
                return Command::Run(Run {
                    program: Program::Text(text.clone()),
                    arguments: words[at..].to_vec(),
                    first_index: at,
                    options: None,
                    unbuffered,
                });
            }
            // `env.invocation.optstring`
            Some(b'o') => {
                let Some(string) = words.get(at) else {
                    return Command::Usage;
                };
                at += 1;
                options = Some(Options {
                    directive: directive(string, words.get(at).map(Vec::as_slice)),
                    every_program: word
                        .get(2)
                        .is_some_and(|byte| byte.eq_ignore_ascii_case(&b'd')),
                });
            }
            _ => {}
        }
    }
    // A help word asks for help only where no program is named, so a program that is
    // started with one, as ooRexx ignores it, runs as before (`env.invocation.help`).
    if help { Command::Help } else { Command::Usage }
}

/// Reads the words after `rexxc` (`env.invocation.rexxc.words`).
pub fn read_rexxc(words: &[Vec<u8>]) -> Result<Compile, Refused> {
    let (program, rest) = words.split_first().ok_or(Refused::NoWords)?;
    let (output, flags) = match rest.split_first() {
        Some((name, flags)) if !is_dashed(name) => (Some(name), flags),
        _ => (None, rest),
    };
    let mut compile = Compile {
        program: program.clone(),
        output: output.cloned(),
        silent: false,
        encode: false,
    };
    for flag in flags {
        match letter(flag).filter(|_| is_dashed(flag)) {
            Some(b's') => compile.silent = true,
            Some(b'e') => compile.encode = true,
            _ => return Err(Refused::Incorrect),
        }
    }
    Ok(compile)
}

/// Whether `word` begins with a minus sign, as option words and flags do.
fn is_dashed(word: &[u8]) -> bool {
    word.first() == Some(&b'-')
}

/// The byte after the first one of `word`, a letter in lower case. It alone says which option word
/// or flag `word` is.
fn letter(word: &[u8]) -> Option<u8> {
    word.get(1).map(u8::to_ascii_lowercase)
}

/// How many bytes of a directive are read (`env.invocation.optstring`).
const DIRECTIVE_BYTES: usize = 511;

/// The directive that `string`, the string of `-o`, is read as, where `next` is the word after it
/// (`env.invocation.optstring`).
fn directive(string: &[u8], next: Option<&[u8]>) -> Vec<u8> {
    if string.is_empty() && next.is_some_and(|word| word.starts_with(b":")) {
        return Vec::new();
    }
    let second = string.iter().skip_while(|byte| **byte == b' ').nth(1);
    let mut directive = Vec::new();
    if second != Some(&b':') {
        directive.extend_from_slice(b"::OPTIONS ");
    }
    directive.extend_from_slice(string);
    directive.truncate(DIRECTIVE_BYTES);
    directive
}

#[cfg(test)]
mod edge_tests;
#[cfg(test)]
mod tests;
