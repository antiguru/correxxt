//! A program as an interpreter holds it, and the parses a process shares.
//!
//! What parsing a program gives never changes and names no object of an
//! interpreter, so every instance of a process may read one parse. What an
//! instance adds, its objects and its settings, is filed under the program's
//! id and stays its own.

use std::hash::{BuildHasher, Hash, Hasher};
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use crate::ir::{Chunk, ChunkCode, Refused};
use crate::plan::PlanShape;
use crate::trace::ChunkTrace;

use correxxt_forks::{Mutex, OnceLock, Order};

use correxxt_parse::{
    Access, Body, CodeBody, Directive, DirectiveKind, GuardOption, MethodDirective, ParseError,
    Program, ProgramSource, Protection, Rejected, RoutineDirective, SymbolTable,
};

/// A parsed program, which other instances of the process may hold too.
#[derive(Clone)]
pub(crate) struct LoadedProgram(Arc<Loaded>);

struct Loaded {
    program: Program,
    /// This parse is the built-in library or is retained in PARSES. The
    /// process lock serializes admission/eviction with artifact insertion;
    /// the atomic lets an interpreter cheaply decline unretained parses.
    retained: AtomicBool,
}

impl Deref for LoadedProgram {
    type Target = Program;

    #[inline]
    fn deref(&self) -> &Program {
        &self.0.program
    }
}

impl LoadedProgram {
    /// Only the retained parse of an exact body may share its derived tables.
    /// The identity includes the interpreted source kind and every parsed
    /// directive because it is the identity of the parsed program itself.
    pub(crate) fn shared_body(
        &self,
        directive: Option<usize>,
        body: &CodeBody,
        symbols: &SymbolTable,
        source: &ProgramSource,
    ) -> Option<&Self> {
        (self.0.retained.load(Ordering::Relaxed)
            && std::ptr::eq(symbols, &self.symbols)
            && std::ptr::eq(source, &self.source)
            && crate::activation::body_of(self, directive)
                .is_some_and(|expected| std::ptr::eq(expected, body)))
        .then_some(self)
    }

    /// Whether this is the parse of `source`, compared in whole.
    fn is_of(&self, source: &ProgramSource) -> bool {
        self.source == *source
    }
}

impl From<Program> for LoadedProgram {
    fn from(program: Program) -> Self {
        LoadedProgram(Arc::new(Loaded {
            program,
            retained: AtomicBool::new(false),
        }))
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
    static LIBRARY: OnceLock<Result<LoadedProgram, ParseError>> = OnceLock::ordered(Order::Program);
    let library = LIBRARY.get_or_init(|| {
        let library = &correxxt_lib::LIBRARY;
        correxxt_parse::program_from_static_image(library.image, library.source)
            .map_or_else(
                || correxxt_parse::parse_known_program(library.source.to_vec()),
                Ok,
            )
            .map(|program| {
                let program = LoadedProgram::from(program);
                program.0.retained.store(true, Ordering::Relaxed);
                program
            })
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
static PARSES: Mutex<Parses> = Mutex::new(Order::Parses, Parses::new());

/// The program in `source`, parsed, or as an earlier call for an equal source
/// and form parsed it.
///
/// # Errors
///
/// The first error in it, together with the source.
pub(crate) fn read(source: ProgramSource, form: ReadAs) -> Result<LoadedProgram, Rejected> {
    let hash = rustc_hash::FxBuildHasher.hash_one(&source);
    let found = PARSES.lock().find(hash, &form);
    if let Found::Program(program) = &found
        && program.is_of(&source)
    {
        return Ok(program.clone());
    }
    let program = form.of(correxxt_parse::program_from(source)?);
    if matches!(found, Found::Seen) && program.source.size() <= Parses::BYTES {
        PARSES.lock().keep(hash, &form, &program);
    }
    Ok(program)
}

/// Identity of an artifact of one retained parse. Owning the Weak keeps
/// the address from being reused even if the parse itself is evicted; the
/// cache does not hold the source or AST alive. Body ordinal is intrinsic
/// to that parse, unlike an interpreter's ProgramId.
#[derive(Clone)]
struct ArtifactKey<M> {
    program: Weak<Loaded>,
    directive: Option<usize>,
    mode: M,
}

impl<M: Eq> PartialEq for ArtifactKey<M> {
    fn eq(&self, other: &Self) -> bool {
        self.program.ptr_eq(&other.program)
            && self.directive == other.directive
            && self.mode == other.mode
    }
}

impl<M: Eq> Eq for ArtifactKey<M> {}

impl<M: Hash> Hash for ArtifactKey<M> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.program.as_ptr().hash(state);
        self.directive.hash(state);
        self.mode.hash(state);
    }
}

struct Artifact<V> {
    value: Arc<V>,
    bytes: usize,
    used: u64,
}

/// Bounded independently of source bytes: one parse may derive many tables.
/// The caller supplies the owned allocations of each immutable artifact.
struct Artifacts<M, V> {
    entries: rustc_hash::FxHashMap<ArtifactKey<M>, Artifact<V>>,
    bytes: usize,
    clock: u64,
}

impl<M: Hash + Eq + Clone, V> Artifacts<M, V> {
    const ENTRIES: usize = 2048;
    const BYTES: usize = 8 << 20;

    const fn new() -> Self {
        Self {
            entries: rustc_hash::FxHashMap::with_hasher(rustc_hash::FxBuildHasher),
            bytes: 0,
            clock: 0,
        }
    }

    fn get(&mut self, key: &ArtifactKey<M>) -> Option<Arc<V>> {
        self.clock = self.clock.wrapping_add(1);
        self.entries.get_mut(key).map(|entry| {
            entry.used = self.clock;
            Arc::clone(&entry.value)
        })
    }

    fn keep(&mut self, key: ArtifactKey<M>, value: Arc<V>, bytes: usize) -> Arc<V> {
        if let Some(kept) = self.get(&key) {
            return kept;
        }
        if bytes > Self::BYTES {
            return value;
        }
        if self.entries.len() >= Self::ENTRIES || self.bytes + bytes > Self::BYTES {
            // Make room for a batch of insertions. Otherwise a workload
            // cycling past either cap sorts the whole map on every miss.
            // The low-water mark is not an admission limit: a single large
            // artifact may use up to the original hard byte cap.
            let target_entries = Self::ENTRIES * 3 / 4;
            let target_bytes = (Self::BYTES * 3 / 4).max(bytes);
            let mut oldest: Vec<_> = self
                .entries
                .iter()
                .map(|(key, entry)| (entry.used, key.clone()))
                .collect();
            oldest.sort_unstable_by_key(|(used, _)| *used);
            for (_, evicted) in oldest {
                self.bytes -= self
                    .entries
                    .remove(&evicted)
                    .expect("the entry remains")
                    .bytes;
                if self.entries.len() < target_entries && self.bytes + bytes <= target_bytes {
                    break;
                }
            }
        }
        self.entries.insert(
            key,
            Artifact {
                value: Arc::clone(&value),
                bytes,
                used: self.clock,
            },
        );
        self.bytes += bytes;
        value
    }

    fn forget(&mut self, program: &Arc<Loaded>) {
        let identity = Arc::downgrade(program);
        let mut bytes = 0;
        self.entries.retain(|key, entry| {
            let kept = !key.program.ptr_eq(&identity);
            if !kept {
                bytes += entry.bytes;
            }
            kept
        });
        self.bytes -= bytes;
    }
}

/// Build outside the process lock. Concurrent first calls may duplicate the
/// work, but only the winner remains in the bounded cache.
pub(crate) fn plan_shape(
    program: &LoadedProgram,
    directive: Option<usize>,
    make: impl FnOnce() -> Arc<PlanShape>,
) -> Arc<PlanShape> {
    let key = ArtifactKey {
        program: Arc::downgrade(&program.0),
        directive,
        mode: (),
    };
    let kept = PARSES.lock().plans.get(&key);
    if let Some(kept) = kept {
        return kept;
    }
    let shape = make();
    let bytes = shape.cache_bytes();
    let mut parses = PARSES.lock();
    if program.0.retained.load(Ordering::Relaxed) {
        parses.plans.keep(key, shape, bytes)
    } else {
        // The parse was displaced while this thread built the artifact.
        shape
    }
}

/// Use validated immutable code, with all runtime caches newly materialized.
/// The trace setting and whether its external switches were settled are part
/// of the identity. Reduced widths in tests deliberately bypass the cache.
pub(crate) fn chunk(
    program: &LoadedProgram,
    directive: Option<usize>,
    trace: ChunkTrace,
    settled: bool,
    make: impl FnOnce() -> Result<Chunk, Refused>,
) -> Result<Chunk, Refused> {
    if crate::ir::Widths::current() != crate::ir::Widths::REAL {
        return make();
    }
    let key = ArtifactKey {
        program: Arc::downgrade(&program.0),
        directive,
        mode: (trace, settled),
    };
    let kept = PARSES.lock().chunks.get(&key);
    if let Some(kept) = kept {
        return Ok(Chunk::from_code(kept));
    }
    let chunk = make()?;
    let code = chunk.immutable_code();
    let bytes = code.cache_bytes();
    // The other first reader may have won. Our freshly compiled code is
    // equivalent, so keep its local wrapper without another memo allocation.
    let mut parses = PARSES.lock();
    if program.0.retained.load(Ordering::Relaxed) {
        parses.chunks.keep(key, code, bytes);
    }
    Ok(chunk)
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
    plans: Artifacts<(), PlanShape>,
    chunks: Artifacts<(ChunkTrace, bool), ChunkCode>,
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
            plans: Artifacts::new(),
            chunks: Artifacts::new(),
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
        let replaced = self.take(hash, form);
        program.0.retained.store(true, Ordering::Relaxed);
        self.remember(Entry {
            hash,
            form: form.clone(),
            program: Some(program.clone()),
        });
        if let Some(Entry {
            program: Some(replaced),
            ..
        }) = replaced
        {
            self.release(&replaced);
        }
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
            let removed = self.entries.remove(0);
            bytes -= removed.bytes();
            if let Some(program) = removed.program {
                self.release(&program);
            }
        }
    }

    fn release(&mut self, program: &LoadedProgram) {
        // Ordinarily an Arc has one cache entry. Keep admission if an entry
        // for it remains, including when a concurrent read replaced itself.
        if self.entries.iter().any(|entry| {
            entry
                .program
                .as_ref()
                .is_some_and(|kept| Arc::ptr_eq(&kept.0, &program.0))
        }) {
            return;
        }
        program.0.retained.store(false, Ordering::Relaxed);
        self.plans.forget(&program.0);
        self.chunks.forget(&program.0);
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

#[cfg(test)]
mod artifact_tests {
    use super::*;

    #[test]
    fn artifacts_are_bounded_by_weight_as_well_as_entry_count() {
        let program = ProgramSource::new(b"nop".to_vec(), correxxt_parse::SourceKind::Program);
        let program = read(program, ReadAs::Program).expect("parse");
        let key = |directive| ArtifactKey {
            program: Arc::downgrade(&program.0),
            directive: Some(directive),
            mode: (),
        };
        let mut cache: Artifacts<(), u32> = Artifacts::new();
        let quarter = Artifacts::<(), u32>::BYTES / 4;
        for id in 1..=4 {
            cache.keep(key(id), Arc::new(u32::try_from(id).unwrap()), quarter);
        }
        assert_eq!(*cache.get(&key(1)).unwrap(), 1);
        cache.keep(key(5), Arc::new(5), quarter);
        assert!(cache.get(&key(2)).is_none());
        assert!(cache.get(&key(3)).is_none());
        for id in [1, 4, 5] {
            assert_eq!(*cache.get(&key(id)).unwrap(), u32::try_from(id).unwrap());
        }
        assert_eq!(cache.bytes, 3 * quarter);
        // The batch leaves room for the next insertion without evicting.
        cache.keep(key(6), Arc::new(6), quarter);
        assert!(cache.get(&key(4)).is_some());
        assert_eq!(cache.bytes, 4 * quarter);
        cache.keep(key(7), Arc::new(7), Artifacts::<(), u32>::BYTES + 1);
        assert!(cache.get(&key(7)).is_none());
        assert_eq!(cache.bytes, 4 * quarter);
    }

    #[test]
    fn artifacts_are_bounded_by_entries_even_when_tiny() {
        let program = LoadedProgram::from(correxxt_parse::parse_program(b"nop".to_vec()).unwrap());
        let key = |directive| ArtifactKey {
            program: Arc::downgrade(&program.0),
            directive: Some(directive),
            mode: (),
        };
        let mut cache: Artifacts<(), usize> = Artifacts::new();
        let cap = Artifacts::<(), usize>::ENTRIES;
        let target = cap * 3 / 4;
        for index in 0..cap {
            cache.keep(key(index), Arc::new(index), 1);
        }
        // Make the oldest entry hot: the batch must keep it.
        assert_eq!(*cache.get(&key(0)).unwrap(), 0);
        cache.keep(key(cap), Arc::new(cap), 1);
        assert_eq!(cache.entries.len(), target);
        assert_eq!(cache.bytes, target);
        assert!(cache.get(&key(1)).is_none());
        assert!(cache.get(&key(cap - target + 1)).is_none());
        assert_eq!(*cache.get(&key(0)).unwrap(), 0);
        assert_eq!(
            *cache.get(&key(cap - target + 2)).unwrap(),
            cap - target + 2
        );
        // Fill the headroom without evicting any more entries.
        for index in cap + 1..=cap + (cap - target) {
            cache.keep(key(index), Arc::new(index), 1);
        }
        assert_eq!(cache.entries.len(), cap);
        assert_eq!(cache.bytes, cap);
        assert!(cache.get(&key(0)).is_some());
    }

    #[test]
    fn one_artifact_may_exceed_the_low_water_mark_but_not_the_hard_cap() {
        let program = LoadedProgram::from(correxxt_parse::parse_program(b"nop".to_vec()).unwrap());
        let key = |directive| ArtifactKey {
            program: Arc::downgrade(&program.0),
            directive: Some(directive),
            mode: (),
        };
        let mut cache: Artifacts<(), u32> = Artifacts::new();
        let cap = Artifacts::<(), u32>::BYTES;
        cache.keep(key(1), Arc::new(1), cap / 2);
        let large = cap * 7 / 8;
        cache.keep(key(2), Arc::new(2), large);
        assert!(cache.get(&key(1)).is_none());
        assert_eq!(*cache.get(&key(2)).unwrap(), 2);
        assert_eq!(cache.bytes, large);
        cache.keep(key(3), Arc::new(3), cap);
        assert!(cache.get(&key(2)).is_none());
        assert_eq!(*cache.get(&key(3)).unwrap(), 3);
        assert_eq!(cache.bytes, cap);
        cache.keep(key(4), Arc::new(4), cap + 1);
        assert!(cache.get(&key(4)).is_none());
        assert_eq!(*cache.get(&key(3)).unwrap(), 3);
        assert_eq!(cache.bytes, cap);
    }

    #[test]
    fn retiring_a_parse_revokes_admission_and_releases_artifacts_but_not_live_wrappers() {
        use crate::plan::{BodyKind, Plan};
        use crate::trace::TraceMode;
        let mut parses = Parses::new();
        let form = ReadAs::Program;
        let program = LoadedProgram::from(
            correxxt_parse::parse_program(b"say 'kept code'".to_vec()).unwrap(),
        );
        parses.keep(1, &form, &program);
        assert!(program.0.retained.load(Ordering::Relaxed));
        let trace = ChunkTrace::of(TraceMode::NORMAL);
        let plan = Plan::build(
            &program.main,
            &program.symbols,
            Some(&program.source),
            BodyKind::Plain,
        );
        let chunk = crate::ir::compile(&program.main, &program.symbols, &plan, trace).unwrap();
        let code = chunk.immutable_code();
        let shape = Arc::new(PlanShape::default());
        let plan_key = ArtifactKey {
            program: Arc::downgrade(&program.0),
            directive: None,
            mode: (),
        };
        let chunk_key = ArtifactKey {
            program: Arc::downgrade(&program.0),
            directive: None,
            mode: (trace, true),
        };
        parses
            .plans
            .keep(plan_key.clone(), Arc::clone(&shape), shape.cache_bytes());
        parses
            .chunks
            .keep(chunk_key.clone(), Arc::clone(&code), code.cache_bytes());
        assert!(parses.plans.get(&plan_key).is_some());
        assert!(parses.chunks.get(&chunk_key).is_some());
        for index in 2..=u64::try_from(Parses::ENTRIES).unwrap() + 1 {
            parses.find(index, &form);
        }
        assert!(!program.0.retained.load(Ordering::Relaxed));
        assert!(parses.plans.get(&plan_key).is_none());
        assert!(parses.chunks.get(&chunk_key).is_none());
        assert_eq!(parses.plans.bytes, 0);
        assert_eq!(parses.chunks.bytes, 0);
        // A running interpreter still owns its local wrapper even though the
        // process cache no longer owns the code.
        assert!(Arc::ptr_eq(&chunk.immutable_code(), &code));
    }
}
