//! A program as an interpreter holds it, and the parses a process shares.
//!
//! What parsing a program gives never changes and names no object of an
//! interpreter, so every instance of a process may read one parse. What an
//! instance adds, its objects and its settings, is filed under the program's
//! id and stays its own.

use std::hash::BuildHasher;
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use correxxt_parse::{
    Access, Body, Directive, DirectiveKind, GuardOption, MethodDirective, ParseError, Program,
    ProgramSource, Protection, Rejected, RoutineDirective,
};

/// A parsed program, which other instances of the process may hold too.
#[derive(Clone)]
pub(crate) struct LoadedProgram(Arc<Program>);

impl Deref for LoadedProgram {
    type Target = Program;

    #[inline]
    fn deref(&self) -> &Program {
        &self.0
    }
}

impl LoadedProgram {
    /// Whether this is the parse of `source`, compared in whole.
    fn is_of(&self, source: &ProgramSource) -> bool {
        self.source == *source
    }
}

impl From<Program> for LoadedProgram {
    fn from(program: Program) -> Self {
        LoadedProgram(Arc::new(program))
    }
}

/// The interpreter's own library program, read once in a process: from the
/// image its build parsed it into, or parsed where that image is refused.
///
/// # Errors
///
/// Where the library's source has an error, which
/// `the_library_program_passes_the_declaration_checks` finds first.
pub(crate) fn library() -> Result<LoadedProgram, &'static ParseError> {
    static LIBRARY: OnceLock<Result<LoadedProgram, ParseError>> = OnceLock::new();
    let library = LIBRARY.get_or_init(|| {
        let library = &correxxt_lib::LIBRARY;
        correxxt_parse::program_from_static_image(library.image, library.source)
            .map_or_else(
                || correxxt_parse::parse_known_program(library.source.to_vec()),
                Ok,
            )
            .map(LoadedProgram::from)
    });
    match library {
        Ok(program) => Ok(program.clone()),
        Err(error) => Err(error),
    }
}

/// What a source is read as.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum ReadAs {
    /// A program, whose main body runs before its directives' code.
    Program,
    /// A method of this name: the main body is the method's, in a directive
    /// after the source's own, and the program's main body is empty.
    Method(Box<[u8]>),
    /// [`ReadAs::Method`] for a routine. One restored from an image keeps the
    /// name the image gives it.
    Routine(Box<[u8]>),
}

impl ReadAs {
    /// The form of a routine called `name`, or else of a method.
    pub(crate) fn executable(name: &[u8], routine: bool) -> ReadAs {
        match routine {
            true => ReadAs::Routine(name.into()),
            false => ReadAs::Method(name.into()),
        }
    }

    /// `parsed`, a whole program, in this form.
    pub(crate) fn of(&self, mut parsed: Program) -> LoadedProgram {
        let mut main = || Some(Body::new(std::mem::take(&mut parsed.main)));
        let kind = match self {
            ReadAs::Program => return parsed.into(),
            ReadAs::Routine(name) => DirectiveKind::Routine(Box::new(RoutineDirective {
                name: parsed.source.image_name().unwrap_or(name).into(),
                access: Access::default(),
                external: None,
                body: main(),
            })),
            ReadAs::Method(name) => DirectiveKind::Method(Box::new(MethodDirective {
                name: name.clone(),
                class_method: false,
                attribute: false,
                abstract_: false,
                access: Access::default(),
                protection: Protection::default(),
                guard: GuardOption::default(),
                external: None,
                delegate: None,
                body: main(),
            })),
        };
        parsed.directives.push(Directive {
            kind,
            clause_span: 0..0,
        });
        parsed.into()
    }
}

/// The process's [`Parses`].
pub(crate) fn parses() -> MutexGuard<'static, Parses> {
    static PARSES: Mutex<Parses> = Mutex::new(Parses::new());
    PARSES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The program in `source`, parsed, or as an earlier call for an equal source
/// and form parsed it.
///
/// # Errors
///
/// The first error in it, together with the source.
pub(crate) fn read(source: ProgramSource, form: ReadAs) -> Result<LoadedProgram, Rejected> {
    let hash = rustc_hash::FxBuildHasher.hash_one(&source);
    let found = parses().find(hash, &form);
    if let Found::Program(program) = &found
        && program.is_of(&source)
    {
        return Ok(program.clone());
    }
    let program = form.of(correxxt_parse::program_from(source)?);
    if let Found::Seen = found {
        parses().keep(hash, &form, &program);
    }
    Ok(program)
}

/// What [`Parses`] knows of a source.
enum Found {
    /// Nothing until now.
    New,
    /// It was read before, and its parse was not kept.
    Seen,
    /// A parse of a source with the same hash.
    Program(LoadedProgram),
}

/// The parses kept for later calls of [`read`]. One is kept when its source is
/// read for the second time, so that a process that reads each program once
/// keeps none past its interpreter.
pub(crate) struct Parses {
    /// The least recently used first.
    entries: Vec<Entry>,
}

struct Entry {
    hash: u64,
    form: ReadAs,
    /// The parse, once it is kept.
    program: Option<LoadedProgram>,
}

impl Entry {
    /// The size of the source whose parse this keeps.
    fn bytes(&self) -> usize {
        self.program
            .as_ref()
            .map_or(0, |program| program.source.size())
    }
}

impl Parses {
    /// The most sources remembered.
    const ENTRIES: usize = 128;
    /// The most source text whose parses are kept. Measured on a package of
    /// 4,000 short methods, a parse takes 35 times its text.
    const BYTES: usize = 1 << 20;

    const fn new() -> Parses {
        Parses {
            entries: Vec::new(),
        }
    }

    /// What is known of the source with `hash` read as `form`, which is
    /// remembered from now on.
    fn find(&mut self, hash: u64, form: &ReadAs) -> Found {
        let entry = self.take(hash, form);
        let found = match &entry {
            None => Found::New,
            Some(Entry { program: None, .. }) => Found::Seen,
            Some(Entry {
                program: Some(program),
                ..
            }) => Found::Program(program.clone()),
        };
        self.remember(entry.unwrap_or_else(|| Entry {
            hash,
            form: form.clone(),
            program: None,
        }));
        found
    }

    /// Keeps `program`, the parse of the source with `hash` read as `form`,
    /// unless it is too large.
    fn keep(&mut self, hash: u64, form: &ReadAs, program: &LoadedProgram) {
        if program.source.size() > Self::BYTES {
            return;
        }
        self.take(hash, form);
        self.remember(Entry {
            hash,
            form: form.clone(),
            program: Some(program.clone()),
        });
    }

    fn take(&mut self, hash: u64, form: &ReadAs) -> Option<Entry> {
        let at = self
            .entries
            .iter()
            .position(|entry| entry.hash == hash && entry.form == *form)?;
        Some(self.entries.remove(at))
    }

    /// Adds `entry` and gives up the least recently used ones that it leaves
    /// no room for.
    fn remember(&mut self, entry: Entry) {
        self.entries.push(entry);
        let mut bytes: usize = self.entries.iter().map(Entry::bytes).sum();
        while self.entries.len() > Self::ENTRIES || bytes > Self::BYTES {
            bytes -= self.entries.remove(0).bytes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use correxxt_parse::SourceKind;

    /// [`read`] for the program `text`.
    fn read_text(text: &str, form: ReadAs) -> LoadedProgram {
        let source = ProgramSource::new(text.into(), SourceKind::Program);
        read(source, form).unwrap_or_else(|_| panic!("{text:?} parses"))
    }

    fn same(left: &LoadedProgram, right: &LoadedProgram) -> bool {
        Arc::ptr_eq(&left.0, &right.0)
    }

    #[test]
    fn a_source_read_twice_is_parsed_no_more() {
        let read = |form: &ReadAs| read_text("say 'read twice'", form.clone());
        let routine = ReadAs::executable(b"r", true);
        for form in [ReadAs::Program, routine, ReadAs::executable(b"r", false)] {
            let (first, second, third) = (read(&form), read(&form), read(&form));
            assert!(!same(&first, &second), "{form:?}: kept at its first read");
            assert!(same(&second, &third), "{form:?}: parsed a third time");
            assert_eq!(
                second.directives.len(),
                usize::from(form != ReadAs::Program)
            );
        }
    }

    #[test]
    fn a_source_that_differs_is_parsed() {
        let sources = ["say 'one'", "say 'two'", "say 'one'\n"];
        let kept = sources.map(|text| {
            read_text(text, ReadAs::Program);
            read_text(text, ReadAs::Program)
        });
        for (text, program) in sources.iter().zip(&kept) {
            assert_eq!(
                program.source.span_bytes(0..text.len()),
                Some(text.as_bytes())
            );
            assert_eq!(program.source.size(), text.len());
        }
    }

    #[test]
    fn a_parse_is_told_from_one_of_another_text() {
        let source = |text: &str| ProgramSource::new(text.into(), SourceKind::Program);
        let program = read_text("say 'text'", ReadAs::Program);
        assert!(program.is_of(&source("say 'text'")));
        assert!(!program.is_of(&source("say 'next'")));
    }

    #[test]
    fn a_source_is_remembered_by_its_form() {
        let mut parses = Parses::new();
        let form = ReadAs::Program;
        assert!(matches!(parses.find(1, &form), Found::New));
        assert!(matches!(parses.find(1, &form), Found::Seen));
        parses.keep(1, &form, &read_text("nop", form.clone()));
        let Found::Program(found) = parses.find(1, &form) else {
            panic!("the parse is kept");
        };
        assert_eq!(found.source.size(), 3);
        assert!(matches!(
            parses.find(1, &ReadAs::executable(b"", true)),
            Found::New
        ));
    }

    #[test]
    fn the_least_recently_used_parse_makes_room() {
        let mut parses = Parses::new();
        let form = ReadAs::Program;
        let half = LoadedProgram::from(
            correxxt_parse::parse_program(vec![b' '; Parses::BYTES / 2]).expect("blanks parse"),
        );
        for hash in [1, 2] {
            parses.keep(hash, &form, &half);
        }
        assert!(matches!(parses.find(1, &form), Found::Program(_)));
        parses.keep(3, &form, &half);
        let known = |parses: &Parses| -> Vec<u64> {
            parses.entries.iter().map(|entry| entry.hash).collect()
        };
        assert_eq!(known(&parses), [1, 3]);
        for hash in 10..10 + u64::try_from(Parses::ENTRIES).expect("a small number") {
            parses.find(hash, &form);
        }
        assert_eq!(parses.entries.len(), Parses::ENTRIES);
        assert!(!known(&parses).contains(&3));
    }

    #[test]
    fn the_library_is_read_once() {
        let read = || library().unwrap_or_else(|_| panic!("the library parses"));
        assert!(same(&read(), &read()));
    }
}
