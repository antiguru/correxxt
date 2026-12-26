//! The `hostemu` library: the command environment `HostEmu`, which has the
//! `EXECIO`, `HI`, `TS` and `TE` commands of a mainframe
//! (`r[hostemu.index.load]`).

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};

use rustc_hash::FxHashMap;

use crate::command::{CommandOutcome, ReturnStatus};
use crate::{Failure, Interp};

/// The return code of a command that is not understood and of a file that
/// does not open.
const BAD_COMMAND: i32 = 24;
/// The return code of a read that finds fewer lines than it was asked for.
const END_OF_FILE: i32 = 2;
/// The return code of a read that fails (`r[hostemu.index.deviation.262]`).
const READ_FAILED: i32 = 103;
/// What the error number of a write that fails is added to for the return code.
const WRITE_FAILED: i32 = 100;
/// The return code of a stem that cannot be used.
const BAD_STEM: i32 = 2008;

/// The longest token, and the longest name of a stem, its period included.
const LONGEST_TOKEN: usize = 1023;
const LONGEST_STEM: usize = 250;

const SESSION: &[u8] = b"SESSION";

/// How much text `DISKW` holds back at most.
const BLOCK: usize = 4096;

const LINE_END: &[u8] = if cfg!(windows) { b"\r\n" } else { b"\n" };

/// The files that are open, by the name the command gave.
#[derive(Default)]
pub(crate) struct OpenFiles(FxHashMap<Vec<u8>, OpenFile>);

/// A command of the environment.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Halt,
    Trace(bool),
    ExecIo(ExecIo),
}

#[derive(Debug, PartialEq, Eq)]
struct ExecIo {
    write: bool,
    /// How many lines, or `None` for all.
    count: Option<usize>,
    file: Vec<u8>,
    /// Which line to begin with, where 1 is the one that is next.
    first: usize,
    finis: bool,
    target: Target,
}

/// Where the lines go, or come from.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    Queue { lifo: bool },
    Stem(Vec<u8>),
    Nowhere,
}

/// Why a command did not do all of its work.
enum Broken {
    /// The command is not understood.
    Command,
    /// The file does not open, or a line did not get onto the queue.
    File,
    /// The file does not give its lines.
    Read,
    /// The file does not take the lines, for the reason the error number names.
    Write(i32),
    /// The stem cannot be used.
    Stem,
}

/// Runs `command`.
pub(crate) fn run(interp: &mut Interp, command: &[u8]) -> Result<CommandOutcome, Failure> {
    let ended = match parse(command) {
        None => Err(Broken::Command),
        Some(Command::Halt) => {
            interp.halt_running();
            Ok(0)
        }
        Some(Command::Trace(on)) => {
            interp.trace_from_next_clause(on);
            Ok(0)
        }
        Some(Command::ExecIo(io)) => exec_io(interp, &io),
    };
    let (rc, status) = match ended {
        Ok(rc) => (rc, ReturnStatus::Normal),
        Err(Broken::Stem) => (BAD_STEM, ReturnStatus::Normal),
        Err(Broken::File) => (BAD_COMMAND, ReturnStatus::Failure),
        Err(Broken::Read) => (READ_FAILED, ReturnStatus::Failure),
        Err(Broken::Write(number)) => (WRITE_FAILED + number, ReturnStatus::Normal),
        Err(Broken::Command) => {
            interp.write_err(b"HostEmu does not know this command: ");
            interp.write_err(command);
            interp.write_err(b"\n");
            (BAD_COMMAND, ReturnStatus::Error)
        }
    };
    Ok(interp.classic_outcome(rc.to_string().into_bytes(), status))
}

/// Opens the file where it is not open, moves the lines, and closes it where
/// the command says so, after an error too.
fn exec_io(interp: &mut Interp, io: &ExecIo) -> Result<i32, Broken> {
    if let Target::Stem(stem) = &io.target
        && stem.len() > LONGEST_STEM
    {
        return Err(Broken::Stem);
    }
    let mut files = std::mem::take(&mut interp.environments.hostemu_files);
    // Without a line to write a file is not opened, so it is not emptied.
    let lines = if io.write && !files.0.contains_key(&io.file) {
        has_lines(interp, io)
    } else {
        Ok(true)
    };
    let ended = match lines {
        Ok(true) => match open(interp, &mut files, io) {
            Ok(file) if io.write => write(interp, file, io),
            Ok(file) => read(interp, file, io),
            Err(_) => Err(Broken::File),
        },
        Ok(false) => Ok(0),
        Err(broken) => Err(broken),
    };
    if io.finis {
        files.0.remove(&io.file);
    }
    interp.environments.hostemu_files = files;
    ended
}

fn open<'f>(
    interp: &Interp,
    files: &'f mut OpenFiles,
    io: &ExecIo,
) -> std::io::Result<&'f mut OpenFile> {
    use std::collections::hash_map::Entry;
    match files.0.entry(io.file.clone()) {
        Entry::Occupied(entry) => Ok(entry.into_mut()),
        Entry::Vacant(entry) => {
            let path = if io.file.is_empty() {
                Vec::new()
            } else {
                crate::paths::normalize_bytes(&io.file, interp.cwd_bytes())
            };
            let path = crate::paths::os_path(&path);
            let file = if io.write {
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(path)?
            } else {
                match OpenOptions::new().read(true).write(true).open(path) {
                    Ok(file) => file,
                    // It can still be read (`r[hostemu.index.deviation.262]`).
                    Err(_) => File::open(path)?,
                }
            };
            if file.metadata()?.is_dir() {
                return Err(ErrorKind::IsADirectory.into());
            }
            Ok(entry.insert(OpenFile {
                file,
                ahead: Vec::new(),
                at: 0,
                ended: false,
            }))
        }
    }
}

fn read(interp: &mut Interp, file: &mut OpenFile, io: &ExecIo) -> Result<i32, Broken> {
    let mut lines = 0;
    let mut failed = false;
    for _ in 1..io.first {
        match file.line() {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => {
                failed = true;
                break;
            }
        }
    }
    while !failed && io.count.is_none_or(|count| lines < count) {
        let line = match file.line() {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(_) => {
                failed = true;
                break;
            }
        };
        lines += 1;
        match &io.target {
            Target::Nowhere => {}
            Target::Queue { lifo } => {
                if interp.queue_add(SESSION, line, *lifo) != 0 {
                    return Err(Broken::File);
                }
            }
            Target::Stem(stem) => set(interp, stem, lines, &line)?,
        }
    }
    if let Target::Stem(stem) = &io.target {
        set(interp, stem, 0, lines.to_string().as_bytes())?;
    }
    if failed {
        return Err(Broken::Read);
    }
    match io.count {
        Some(count) if lines < count => Ok(END_OF_FILE),
        _ => Ok(0),
    }
}

/// Whether the command has a line to write (`r[hostemu.index.deviation.262]`).
fn has_lines(interp: &mut Interp, io: &ExecIo) -> Result<bool, Broken> {
    if io.count == Some(0) {
        return Ok(false);
    }
    match &io.target {
        Target::Stem(stem) => {
            if io.count.is_none() && whole(&get(interp, stem, 0)?) == 0 {
                return Ok(false);
            }
            get(interp, stem, 1).map(|_| true)
        }
        _ => Ok(interp.queue_count(SESSION) > 0),
    }
}

/// Writes the lines, many short ones in one piece. The first piece that fails ends the command,
/// so the lines behind it stay on the queue (`r[hostemu.index.fail.write]`).
fn write(interp: &mut Interp, file: &mut OpenFile, io: &ExecIo) -> Result<i32, Broken> {
    let mut text = Vec::new();
    let mut ended = Ok(0);
    match &io.target {
        Target::Stem(stem) => {
            let count = match io.count {
                Some(count) => count,
                None => whole(&get(interp, stem, 0)?),
            };
            for index in 1..=count {
                match get(interp, stem, index) {
                    Ok(line) => put(file, &mut text, &line)?,
                    Err(broken) => {
                        ended = Err(broken);
                        break;
                    }
                }
            }
        }
        _ => {
            let mut lines = 0;
            while io.count.is_none_or(|count| lines < count)
                && let Ok(line) = interp.queue_pull(SESSION)
            {
                lines += 1;
                put(file, &mut text, &line)?;
            }
        }
    }
    file.write(&text)?;
    ended
}

/// Adds `line` to `text`, which is written once it is longer than a block.
fn put(file: &mut OpenFile, text: &mut Vec<u8>, line: &[u8]) -> Result<(), Broken> {
    text.extend_from_slice(line);
    text.extend_from_slice(LINE_END);
    if text.len() > BLOCK {
        file.write(text)?;
        text.clear();
    }
    Ok(())
}

/// The variable that `stem` and `index` name. The symbols of the tail stand
/// for their values.
fn item(stem: &[u8], index: usize) -> Vec<u8> {
    let mut name = stem.to_vec();
    name.extend_from_slice(index.to_string().as_bytes());
    name
}

fn set(interp: &mut Interp, stem: &[u8], index: usize, value: &[u8]) -> Result<(), Broken> {
    if interp.set_symbolic_variable(&item(stem, index), value) {
        Ok(())
    } else {
        Err(Broken::Stem)
    }
}

fn get(interp: &mut Interp, stem: &[u8], index: usize) -> Result<Vec<u8>, Broken> {
    interp
        .symbolic_variable(&item(stem, index))
        .ok_or(Broken::Stem)
}

/// A file with the place its next line is read or written at.
struct OpenFile {
    file: File,
    /// What was read and not used yet is `ahead[at..]`.
    ahead: Vec<u8>,
    at: usize,
    /// Whether a read has met the end. It stays there until the file is closed.
    ended: bool,
}

impl OpenFile {
    /// The next line without its line end, or `None` at the end of the file.
    /// After an error the next call reads on from the same place.
    fn line(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        let mut searched = self.at;
        loop {
            if let Some(length) = self.ahead[searched..]
                .iter()
                .position(|&byte| byte == b'\n')
            {
                let mut line = self.ahead[self.at..searched + length].to_vec();
                self.at = searched + length + 1;
                if cfg!(windows) && line.last() == Some(&b'\r') {
                    line.pop();
                }
                return Ok(Some(line));
            }
            self.ahead.drain(..self.at);
            self.at = 0;
            searched = self.ahead.len();
            let mut chunk = [0; 8192];
            let length = loop {
                if self.ended {
                    break 0;
                }
                match self.file.read(&mut chunk) {
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    read => break read?,
                }
            };
            if length == 0 {
                self.ended = true;
                if self.ahead.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(std::mem::take(&mut self.ahead)));
            }
            self.ahead.extend_from_slice(&chunk[..length]);
        }
    }

    /// Writes `text` where the next line would be read.
    fn write(&mut self, text: &[u8]) -> Result<(), Broken> {
        let unused = self.ahead.len() - self.at;
        let back = i64::try_from(unused).expect("a buffer's length fits");
        let written = if back == 0 {
            Ok(())
        } else {
            self.file.seek(SeekFrom::Current(-back)).map(|_| ())
        }
        .and_then(|()| {
            self.ahead.clear();
            self.at = 0;
            self.file.write_all(text)
        });
        // An error without a number is a file that takes nothing: EIO.
        written.map_err(|error| Broken::Write(error.raw_os_error().unwrap_or(5)))
    }
}

/// The number at the start of `text`, after blanks and a plus sign. It is 0
/// where there is none, or a negative one.
fn whole(text: &[u8]) -> usize {
    let text = text.trim_ascii_start();
    let digits = text.strip_prefix(b"+").unwrap_or(text);
    digits
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .fold(0, |number: usize, digit| {
            number
                .saturating_mul(10)
                .saturating_add(usize::from(digit - b'0'))
        })
}

/// One piece of a command.
#[derive(Debug, PartialEq, Eq)]
enum Token {
    Open,
    All,
    Number(Vec<u8>),
    Word(Vec<u8>),
    Quoted(Vec<u8>),
}

/// The tokens of `command`, or `None` where one is too long. They are parted
/// by blanks, and a word or number ends only at one. A character that starts
/// no token ends the command, and so does a quote that is not closed.
fn tokens(command: &[u8]) -> Option<Vec<Token>> {
    let mut rest = command.split(|&byte| byte == 0).next().unwrap_or_default();
    let mut tokens = Vec::new();
    loop {
        let start = rest.iter().position(|&byte| byte != b' ');
        rest = &rest[start.unwrap_or(rest.len())..];
        let (text, used, quoted) = match rest {
            [b'(', ..] => {
                tokens.push(Token::Open);
                rest = &rest[1..];
                continue;
            }
            [b'*', ..] => {
                tokens.push(Token::All);
                rest = &rest[1..];
                continue;
            }
            [b'"', after @ ..] => match after.iter().position(|&byte| byte == b'"') {
                Some(length) => (&after[..length], length + 2, true),
                None => return Some(tokens),
            },
            [first, ..] if first.is_ascii_alphanumeric() || *first == b'\\' => {
                let blank = rest.iter().position(|&byte| byte == b' ');
                let length = blank.unwrap_or(rest.len());
                (&rest[..length], length, false)
            }
            _ => return Some(tokens),
        };
        if text.len() > LONGEST_TOKEN {
            return None;
        }
        tokens.push(if text.iter().all(u8::is_ascii_digit) {
            Token::Number(text.to_vec())
        } else if quoted {
            Token::Quoted(text.to_vec())
        } else {
            Token::Word(text.to_vec())
        });
        rest = &rest[used..];
    }
}

/// The words that are no names unless they are quoted.
const KEYWORDS: [&str; 11] = [
    "EXECIO", "DISKR", "DISKW", "FINIS", "STEM", "FIFO", "LIFO", "SKIP", "HI", "TS", "TE",
];

/// The keyword that `token` is.
fn keyword(token: &Token) -> Option<&'static str> {
    let Token::Word(word) = token else {
        return None;
    };
    KEYWORDS
        .into_iter()
        .find(|known| word.eq_ignore_ascii_case(known.as_bytes()))
}

/// The name that `token` is, of a file or a stem.
fn name(token: Token) -> Option<Vec<u8>> {
    if keyword(&token).is_some() {
        return None;
    }
    match token {
        Token::Number(text) | Token::Word(text) | Token::Quoted(text) => Some(text),
        Token::Open | Token::All => None,
    }
}

/// The command that `command` spells, or `None` for none.
fn parse(command: &[u8]) -> Option<Command> {
    let mut tokens = tokens(command)?.into_iter().peekable();
    match keyword(&tokens.next()?)? {
        "HI" => tokens.next().is_none().then_some(Command::Halt),
        "TS" => tokens.next().is_none().then_some(Command::Trace(true)),
        "TE" => tokens.next().is_none().then_some(Command::Trace(false)),
        "EXECIO" => {
            let count = match tokens.next()? {
                Token::All => None,
                Token::Number(digits) => Some(whole(&digits)),
                _ => return None,
            };
            let write = match keyword(&tokens.next()?)? {
                "DISKR" => false,
                "DISKW" => true,
                _ => return None,
            };
            let file = name(tokens.next()?)?;
            let mut io = ExecIo {
                write,
                count,
                file,
                first: 1,
                finis: false,
                target: Target::Queue { lifo: false },
            };
            if !write && let Some(Token::Number(digits)) = tokens.peek() {
                io.first = whole(digits);
                tokens.next();
            }
            match tokens.next() {
                None => {}
                Some(Token::Open) => options(&mut io, tokens)?,
                Some(_) => return None,
            }
            Some(Command::ExecIo(io))
        }
        _ => None,
    }
}

/// The options after the parenthesis. Each is there at most once, in any
/// order, and `STEM`, `FIFO` and `LIFO` exclude each other. `DISKW` has only
/// `FINIS` and `STEM`.
fn options(io: &mut ExecIo, mut tokens: impl Iterator<Item = Token>) -> Option<()> {
    let mut skip = false;
    let mut placed = false;
    while let Some(token) = tokens.next() {
        let option = keyword(&token)?;
        match option {
            "FINIS" if !io.finis => io.finis = true,
            "SKIP" if !io.write && !skip => skip = true,
            "FIFO" | "LIFO" if !io.write && !placed => {
                placed = true;
                io.target = Target::Queue {
                    lifo: option == "LIFO",
                };
            }
            "STEM" if !placed => {
                placed = true;
                let stem = name(tokens.next()?)?;
                // The null string is no stem.
                if !stem.is_empty() {
                    io.target = Target::Stem(stem.to_ascii_uppercase());
                }
            }
            _ => return None,
        }
    }
    if skip {
        io.target = Target::Nowhere;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::{Command, ExecIo, OpenFile, Target, parse, whole};
    use std::io::Write as _;

    fn read_all() -> ExecIo {
        ExecIo {
            write: false,
            count: None,
            file: b"a.b".to_vec(),
            first: 1,
            finis: false,
            target: Target::Queue { lifo: false },
        }
    }

    /// A token begins with a character of its own and ends where a blank or
    /// the closing quote says so (`r[hostemu.index.syntax]`).
    #[test]
    fn a_character_that_begins_no_token_ends_the_command() {
        for text in [
            "execio * diskr a.b",
            "  Execio *DISKR \"a.b\"",
            "execio * diskr a.b ) finis",
            "execio * diskr a.b \"finis",
            "execio * diskr a.b\0(finis",
            "execio * diskr a.b (, finis",
        ] {
            assert_eq!(
                parse(text.as_bytes()),
                Some(Command::ExecIo(read_all())),
                "{text}"
            );
        }
        for text in [
            "execio\t* diskr a.b",
            "execio * diskr a.b(finis",
            "execio * diskr a.b\t",
            "execio * diskr .a",
            "execio * diskr finis",
            "",
        ] {
            assert_ne!(
                parse(text.as_bytes()),
                Some(Command::ExecIo(read_all())),
                "{text}"
            );
        }
    }

    /// Each option is there at most once, and one place for the lines
    /// excludes another (`r[hostemu.index.execio]`).
    #[test]
    fn options_do_not_repeat() {
        for options in [
            "finis finis",
            "skip skip",
            "fifo lifo",
            "lifo fifo",
            "stem s. stem s.",
            "stem s. fifo",
            "lifo stem s.",
            "stem",
            "stem finis",
            "stem *",
            "more",
        ] {
            let text = format!("execio 1 diskr f ({options}");
            assert_eq!(parse(text.as_bytes()), None, "{text}");
        }
        for options in ["skip", "fifo", "lifo"] {
            let text = format!("execio 1 diskw f ({options}");
            assert_eq!(parse(text.as_bytes()), None, "{text}");
        }
        let all = Command::ExecIo(ExecIo {
            count: Some(12),
            first: 3,
            finis: true,
            target: Target::Nowhere,
            ..read_all()
        });
        assert_eq!(
            parse(b"execio 012 diskr a.b \"3\" (skip stem \"finis\" finis"),
            Some(all)
        );
        assert_eq!(parse(b"execio 12 diskw a.b 3"), None);
    }

    /// The longest token has 1023 characters.
    #[test]
    fn a_token_of_1024_characters_is_refused() {
        let command = |length| format!("execio * diskr {}", "f".repeat(length));
        assert!(parse(command(1023).as_bytes()).is_some());
        assert_eq!(parse(command(1024).as_bytes()), None);
    }

    #[test]
    fn a_number_ends_at_the_first_character_that_is_no_digit() {
        for (text, number) in [
            ("12", 12),
            (" +3x", 3),
            ("1e3", 1),
            ("-2", 0),
            ("x", 0),
            ("", 0),
            ("99999999999999999999999999", usize::MAX),
        ] {
            assert_eq!(whole(text.as_bytes()), number, "{text}");
        }
    }

    /// Lines longer than one read, and a file that ends in the middle of one.
    #[test]
    fn a_line_can_be_longer_than_one_read() {
        let path = std::env::temp_dir().join(format!("hostemu-lines-{}", std::process::id()));
        let mut file = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .expect("the file");
        let _ = std::fs::remove_file(&path);
        let lengths = [8191, 0, 20_000, 1, 8192];
        for length in lengths {
            let end: &[u8] = if length == 8192 { b"" } else { b"\n" };
            file.write_all(&vec![b'x'; length]).expect("written");
            file.write_all(end).expect("written");
        }
        std::io::Seek::rewind(&mut file).expect("rewound");
        let mut lines = OpenFile {
            file,
            ahead: Vec::new(),
            at: 0,
            ended: false,
        };
        for length in lengths {
            assert_eq!(lines.line().unwrap().map(|line| line.len()), Some(length));
        }
        assert_eq!(lines.line().unwrap(), None);
    }

    /// The lines before an error are answered, and what is there of the next
    /// one is not (`r[hostemu.index.deviation.262]`).
    #[test]
    fn an_error_is_not_the_end_of_the_file() {
        let path = std::env::temp_dir().join(format!("hostemu-unread-{}", std::process::id()));
        let mut lines = OpenFile {
            // It cannot be read.
            file: std::fs::File::create(&path).expect("a file"),
            ahead: b"one\ntw".to_vec(),
            at: 0,
            ended: false,
        };
        std::fs::remove_file(&path).expect("removed");
        assert_eq!(lines.line().unwrap(), Some(b"one".to_vec()));
        assert!(lines.line().is_err());
        assert!(lines.line().is_err());
        assert!(!lines.ended);
    }
}
