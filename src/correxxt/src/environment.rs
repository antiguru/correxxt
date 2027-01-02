//! `.environment`, `.local`, `.context` and `.methods` as objects, the order a
//! `.NAME` resolves in, and the one chokepoint `.environment` and `.local`
//! are read through.

use rustc_hash::FxHashMap;
use std::cell::Cell;
use std::sync::Arc;

use correxxt_core::{BehaviourId, Body, NativeObject, ObjRef};

use crate::dispatch::hash;
use crate::plan::{ClassPackage, Package, ProgramId};
use crate::{Failure, Interp, Loud};

// Where `SAY` output and trace lines go: the `.OUTPUT` and `.TRACEOUTPUT` routes.
mod route;

// Package, `Method` and `Routine` objects and annotation tables, each built once and kept.
mod identities;

/// Which directory a lookup is reading.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum EnvScope {
    Local,
    Environment,
}

/// The directory-lookup security seam.
mod env_seam {
    use super::{EnvScope, Failure, Interp, ObjRef};
    use crate::security::{key, message};

    /// `.environment` and `.local`, readable only with an [`Admitted`].
    pub(super) struct Directories {
        environment: ObjRef,
        local: ObjRef,
    }

    /// Evidence that a directory lookup passed the security seam.
    pub(super) struct Admitted(());

    /// Why a directory is being read, which decides whether the security
    /// manager sees the read at all. **Deliberately not `Copy`**, for the
    /// reason the clearance beside it is not: one trip through the seam
    /// carries one reason.
    pub(super) enum Access {
        /// The class lookup of the environment-symbol search, whose two
        /// manager checks bracket the `.local` read.
        Resolve,
        /// Every other read. The activity's local-environment access and a
        /// class directive's own search reach the directories directly, so a
        /// manager never sees an output route or a directive's target.
        Direct,
    }

    /// What the seam decided about one lookup.
    pub(super) enum Admission {
        /// The manager answered the name itself, and the directory is not
        /// read at all.
        Replaced(ObjRef),
        /// Read the directory.
        Permitted(Admitted),
    }

    /// Records the directory handles at bootstrap.
    pub(super) fn hold(environment: ObjRef, local: ObjRef) -> Directories {
        Directories { environment, local }
    }

    /// **The directory chokepoint (D12, site two).** Every read of `.local`
    /// and of `.environment` passes here, and an [`Access::Resolve`] read is
    /// the one the security manager's `LOCAL` and `ENVIRONMENT` checkpoints
    /// see.
    pub(super) fn admit(
        interp: &mut Interp,
        scope: EnvScope,
        name: &[u8],
        access: &Access,
    ) -> Result<Admission, Failure> {
        let manager = interp.package_security_manager();
        if matches!(access, Access::Direct) || manager.is_none() {
            return Ok(Admission::Permitted(Admitted(())));
        }
        let checkpoint = match scope {
            EnvScope::Local => message::LOCAL,
            EnvScope::Environment => message::ENVIRONMENT,
        };
        let index = interp.text(name);
        interp.roots.activity_mut().push_temp(index);
        let Some(info) = interp.security_check_by(manager, checkpoint, &[(key::NAME, index)])?
        else {
            return Ok(Admission::Permitted(Admitted(())));
        };
        // A manager that handles the name and sets no `RESULT` has hidden it,
        // which the caller
        // reads as a miss.
        match interp.security_entry(info, key::RESULT)? {
            Some(value) => Ok(Admission::Replaced(value)),
            None => Ok(Admission::Permitted(Admitted(()))),
        }
    }

    /// Which of the two `handle` is, or `None` for any other object.
    pub(super) fn which(held: &Directories, handle: ObjRef) -> Option<EnvScope> {
        if handle == held.environment {
            Some(EnvScope::Environment)
        } else if handle == held.local {
            Some(EnvScope::Local)
        } else {
            None
        }
    }

    /// The directory `scope` names, in exchange for a clearance.
    pub(super) fn directory(held: &Directories, admitted: Admitted, scope: EnvScope) -> ObjRef {
        let _ = admitted;
        match scope {
            EnvScope::Local => held.local,
            EnvScope::Environment => held.environment,
        }
    }
}

/// The root name `.environment` is held alive under. Never a Rexx variable
/// name -- `RootSet::add_global` keys by string and a leading period cannot
/// collide with anything a program writes.
const ENVIRONMENT_ROOT: &str = ".environment";

/// The root name `.local` is held alive under.
const LOCAL_ROOT: &str = ".local";

/// The order the interpreter's own entries are put into `.environment`, which
/// is the order `~allIndexes` answers them in, then `LOCAL`, which is a
/// method-table entry. The order is this implementation's own and the spec
/// leaves it unspecified.
static ENVIRONMENT_SEQUENCE: &[&str] = &[
    "INPUTOUTPUTSTREAM",
    "ALARM",
    "ENDOFLINE",
    "COLLECTION",
    "PACKAGE",
    "FALSE",
    "EVENTSEMAPHORE",
    "COMPARATOR",
    "IDENTITYTABLE",
    "REXXINFO",
    "TICKER",
    "OUTPUTSTREAM",
    "NUMERICCOMPARATOR",
    "MAPCOLLECTION",
    "SET",
    "NIL",
    "STRING",
    "TIMESPAN",
    "MESSAGE",
    "OBJECT",
    "CLASS",
    "REXXQUEUE",
    "ORDERABLE",
    "INVERTINGCOMPARATOR",
    "NATIVECOMMANDHANDLER",
    "SINGLETON",
    "METHOD",
    "TRACEOBJECT",
    "COMMANDHANDLER",
    "CASELESSCOMPARATOR",
    "BAG",
    "ORDEREDCOLLECTION",
    "COLUMNCOMPARATOR",
    "LIST",
    "SUPPLIER",
    "DATETIME",
    "STREAMSUPPLIER",
    "TRUE",
    "REXXCONTEXT",
    "STEM",
    "MUTEXSEMAPHORE",
    "QUEUE",
    "FILE",
    "ROUTINE",
    "MONITOR",
    "MUTABLEBUFFER",
    "MESSAGENOTIFICATION",
    "POINTER",
    "STACKFRAME",
    "ALARMNOTIFICATION",
    "INPUTSTREAM",
    "RELATION",
    "DIRECTORY",
    "TABLE",
    "SETCOLLECTION",
    "VARIABLEREFERENCE",
    "STREAM",
    "ENVIRONMENT",
    "DESCENDINGCOMPARATOR",
    "CASELESSDESCENDINGCOMPARATOR",
    "ARGUTIL",
    "COMMANDCONTEXT",
    "COMMANDINPUT",
    "WEAKREFERENCE",
    "CASELESSCOLUMNCOMPARATOR",
    "VALIDATE",
    "ARRAY",
    "COMPARABLE",
    "PROPERTIES",
    "STRINGTABLE",
    "CIRCULARQUEUE",
    "BUFFER",
    "COMMANDOUTPUT",
    "LOCAL",
];

/// The order the interpreter's own entries are put into `.local`, which is the
/// order `~allIndexes` answers them in. Unspecified by the spec, like
/// [`ENVIRONMENT_SEQUENCE`].
static LOCAL_SEQUENCE: &[&str] = &[
    "SYSCARGS",
    "INPUT",
    "TRACEOUTPUT",
    "DEBUGINPUT",
    "STDOUT",
    "OUTPUT",
    "STDERR",
    "STDIN",
    "STDQUE",
    "ERROR",
];

/// `.environment` and `.local`, and the classes the other reflection names are
/// built from.
#[derive(Clone)]
pub(crate) struct EnvironmentModel {
    /// Never changed, and shared with the copies of this model, which other threads may have
    /// (the `template` module): what the module holds has no `Clone`.
    directories: Arc<env_seam::Directories>,
    /// The item standing in for an entry the directory holds and this crate
    /// does not build: one the library bootstrap fills, which no program reads
    /// unfilled. A write replaces one in place, which keeps the order.
    owed: [ObjRef; 1],
    /// A reading of `.local`'s pool and of `.environment`'s, in that order,
    /// from an earlier lookup; one that is not current is read again.
    views: [Option<hash::StoreView>; 2],
    /// What `.context` answers to.
    context: ObjRef,
}

/// A name `.NAME` found absent from `program`'s package local, and the
/// store counters it was found at.
#[derive(Default, Debug)]
pub(crate) struct PackageLocalMiss {
    program: Option<ProgramId>,
    generation: u64,
    writes: u64,
    name: Vec<u8>,
}

/// What one `::ANNOTATE` directive's pairs belong to, once the object that
/// carries them exists.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Annotated {
    /// `::ANNOTATE PACKAGE`. The `REXX` package is a variant of [`Package`]
    /// and no `::ANNOTATE` can name it, so it reaches this key only through
    /// `.Array~package~annotations`, whose table starts empty.
    Package(Package),
    /// A class, by the object its `::CLASS` installed. A class this crate's
    /// own bootstrap built is here too, for the same reason.
    Class(ObjRef),
    /// One entry of a class's method dictionary: the class, which side, and
    /// the name.
    Member(ObjRef, bool, Box<[u8]>),
    /// A method-shaped directive ahead of the file's first `::CLASS`, which
    /// attaches to no class -- `.METHODS`'s own key.
    Unattached(ProgramId, Box<[u8]>),
    /// A `::ROUTINE`, by the directive that declares it.
    Routine(ProgramId, usize),
    /// The one `Routine` object of a library procedure, by its code row.
    LibraryRoutine(usize),
    /// The one `Routine` object of an internal package row, by its
    /// `INTERNAL_ROUTINES` index.
    InternalRoutine(usize),
    /// A method compiled from source text, by a count of its own.
    Compiled(usize),
}

/// Which directive list a reflection name reports on.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum PackageTable {
    /// `.METHODS` -- the methods attached to no class. The parser files a
    /// method under the package rather than a class exactly while
    /// no `::CLASS` has come yet, so these are the method-shaped directives
    /// ahead of the first `::CLASS`. Measured, a lone `::constant sep '/'` and
    /// a lone `::attribute zz` each make `.METHODS` a `StringTable`, and a
    /// `::method foo` under a `::class K` leaves it the string `.METHODS`.
    UnattachedMethods,
    /// `.ROUTINES`.
    Routines,
    /// `.RESOURCES`.
    Resources,
}

impl PackageTable {
    /// Where [`crate::package_state::PackageData::tables`] keeps this table.
    pub(crate) fn index(self) -> usize {
        match self {
            PackageTable::UnattachedMethods => 0,
            PackageTable::Routines => 1,
            PackageTable::Resources => 2,
        }
    }
}

/// What one entry of a package table holds.
enum TableValue {
    /// A `Method` or a `Routine`: the class it answers to, the annotations
    /// it carries, and the directive of this package that declared it.
    /// Nothing here dispatches a `::METHOD` body through `.METHODS`, and a
    /// message neither the class's dictionary nor `NATIVE_METHODS` holds is
    /// 97.1 on either side.
    Instance {
        class: &'static str,
        site: Annotated,
        declared: (ProgramId, usize),
        /// Whether the directive is a `::ROUTINE`, which is the body
        /// `Routine~call` enters.
        routine: bool,
    },
    /// A `::RESOURCE`'s own body lines, which is what `.RESOURCES` holds,
    /// an `Array` filed under the resource's uppercased name.
    /// Measured, a two-line resource's `~items` is `2` and `SAY` of it prints
    /// both lines.
    Lines(Vec<Vec<u8>>),
}

impl Interp {
    /// The directory model, built on first use.
    fn environment_model(&mut self) -> &EnvironmentModel {
        if self.environment.is_none() {
            let model = self.build_environment();
            self.environment = Some(model);
        }
        self.environment
            .as_ref()
            .expect("just built above if it was absent")
    }

    fn build_environment(&mut self) -> EnvironmentModel {
        let context = self
            .classes()
            .lookup("RexxContext")
            .expect("RexxContext is a native class");
        let object_class = self
            .classes()
            .lookup("Object")
            .expect("Object is a native class");

        // Every object below is rooted the instant it exists and before the
        // next allocation, which can collect.
        let frame = self.roots.activity_mut().push_frame();
        let mut owed: [ObjRef; 1] = [ObjRef::NIL];
        for (at, held) in owed.iter_mut().enumerate() {
            *held = self.alloc_with(
                BehaviourId::OBJECT,
                Body::Native(Box::new(NativeObject::new(
                    object_class,
                    *b"an entry the library bootstrap fills",
                ))),
            );
            self.roots.add_global(&format!(".owed{at}"), *held);
        }
        let environment =
            self.interpreter_directory(ENVIRONMENT_ROOT, b"The Environment Directory");
        let local = self.interpreter_directory(LOCAL_ROOT, b"The Local Directory");

        // Native extensions can retain these handles across callbacks. The
        // interpreter already roots both directories for its lifetime.
        for object in [local, environment] {
            self.borrow_native_handle(object);
        }

        // Every native class is in the environment
        // under its uppercased id, and that is all that this crate
        // has to put there beyond the entries added by
        // hand.
        let mut known: FxHashMap<Box<[u8]>, ObjRef> = self
            .classes()
            .registered()
            .map(|(name, id)| (name.as_bytes().into(), id))
            .collect();
        // These entries are not classes, so they are added by hand.
        let true_value = crate::eval::LOGICAL_TRUE;
        let false_value = crate::eval::LOGICAL_FALSE;
        // `REXXINFO` is a pre-built *instance* of a class no environment name
        // reaches, which is why the entry renders as `a RexxInfo` and answers
        // `~class~id` `RexxInfo`. So `.RexxInfo~isA(.Class)` is `0` and
        // `.RexxInfo~class~superClass` is `The Object class`.
        let rexx_info_class = self
            .classes()
            .system_lookup("RexxInfo")
            .expect("RexxInfo is a native class in the kernel directory");
        let rexx_info = self.alloc_with(
            BehaviourId::OBJECT,
            Body::Native(Box::new(NativeObject::new(rexx_info_class, *b"a RexxInfo"))),
        );
        self.roots.activity_mut().push_temp(rexx_info);
        // `.ENDOFLINE` is the platform's line terminator as a String --
        // measured, `c2x(.endOfLine)` is `0A` on Linux and its length is 1. The
        // ooTest framework's own prologue reads it (`OOREXXUNIT.CLS:77`).
        let end_of_line = self.text(crate::version::LINE_END);
        self.roots.activity_mut().push_temp(end_of_line);
        for (name, value) in [
            (b"ENVIRONMENT".as_slice(), environment),
            (b"NIL", ObjRef::NIL),
            (b"TRUE", true_value),
            (b"FALSE", false_value),
            (b"REXXINFO", rexx_info),
            (b"ENDOFLINE", end_of_line),
        ] {
            known.insert(name.into(), value);
        }

        // In the fixed order, so every entry sits at its position and a later
        // write of a name replaces it in place. A name this crate has not built
        // yet is owed until the library bootstrap puts it.
        for name in ENVIRONMENT_SEQUENCE {
            if *name == "LOCAL" {
                continue;
            }
            let value = known.remove(name.as_bytes()).unwrap_or(owed[0]);
            self.put_interpreter_entry(environment, name.as_bytes(), value);
        }
        let mut rest: Vec<(Box<[u8]>, ObjRef)> = known.into_iter().collect();
        rest.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, value) in rest {
            self.put_interpreter_entry(environment, &name, value);
        }
        // `LOCAL` is a method answering the running activity's local
        // directory, and this crate runs one activity.
        hash::directory_put_method_value(self, environment, b"LOCAL", local)
            .expect("a string-keyed store accepts a string index");
        // `Interp::mint_local_directory` builds these before any program runs,
        // once the classes it needs exist.
        for name in LOCAL_SEQUENCE {
            self.put_interpreter_entry(local, name.as_bytes(), owed[0]);
        }
        self.roots.activity_mut().pop_frame(frame);

        EnvironmentModel {
            #[expect(
                clippy::arc_with_non_send_sync,
                reason = "it is `Send` and `Sync` but for the marker of its `ObjRef`s"
            )]
            directories: Arc::new(env_seam::hold(environment, local)),
            owed,
            views: [None, None],
            context,
        }
    }

    /// A `Directory` for `.environment` or `.local`, held alive under `root`
    /// and rendered as `rendered`.
    fn interpreter_directory(&mut self, root: &str, rendered: &[u8]) -> ObjRef {
        let directory = hash::new_directory(self, 0).expect("Directory is not an abstract class");
        self.roots.add_global(root, directory);
        if let Some(object) = self.heap.get_mut(directory)
            && let Body::Instance { name, .. } = &mut object.body
        {
            *name = Some(rendered.into());
        }
        directory
    }

    /// One entry of a directory [`Interp::build_environment`] is filling.
    fn put_interpreter_entry(&mut self, directory: ObjRef, name: &[u8], value: ObjRef) {
        hash::directory_put(self, directory, name, value)
            .expect("a string-keyed store accepts a string index");
    }

    /// Whether `item` stands in for an entry the directory holds and this crate
    /// does not build.
    pub(crate) fn is_owed_entry(&self, item: ObjRef) -> bool {
        self.environment
            .as_ref()
            .is_some_and(|model| model.owed.contains(&item))
    }

    /// `.NAME`'s value: the class lookup's order, then the activation's
    /// reflection names, then the name's own text.
    pub(crate) fn dot_variable(&mut self, dotted: &[u8]) -> Result<ObjRef, Failure> {
        self.dot_variable_in(dotted, None, None)
    }

    /// [`Interp::dot_variable`] for a compiled read, which keeps what the
    /// class lookup answered -- a class, or that it found none -- in `memo`.
    /// The memo is the running program's, and holds while
    /// [`Interp::class_lookup_stamp`] and the class graph's epoch stand: the
    /// class lookup reads the running package's tables and its parents', the
    /// REXX package's, and the class registry's names, and a write to any of
    /// them moves one or the other (the registry's names change only with a
    /// class defined or collected, each of which moves the epoch).
    ///
    /// Past a class lookup that found none, the memo also keeps an item the
    /// package local, `.local` or `.environment` held ([`EnvEntry`]), while no
    /// hash store has been written. Those directories are this interpreter's
    /// own, every change to their entries, methods or unknown method writes a
    /// store or moves its generation, and the package local's miss is
    /// answered under the same two counters
    /// ([`Interp::package_local_symbol`]). What a security manager or a
    /// stored method answered is never kept, and no item is kept while the
    /// running package has a manager to ask: installing one writes the
    /// package's data, which moves [`Interp::class_lookup_stamp`].
    pub(crate) fn dot_variable_memoized(
        &mut self,
        dotted: &[u8],
        memo: &Cell<Option<EnvMemo>>,
    ) -> Result<ObjRef, Failure> {
        let known = memo.get().filter(|held| {
            held.stamp == self.class_lookup_stamp
                && held.epoch == self.classes().epoch()
                && held.program == self.running_program()
        });
        if let Some(held) = known {
            if let Some(class) = held.class {
                return Ok(class);
            }
            if let Some(entry) = held.entry
                && entry.generation == self.store_generation
                && entry.writes == self.store_writes
            {
                debug_assert!(
                    unshared!(self, self.env_entry_recomputed(dotted, entry.value)),
                    "the environment symbol memo answered {dotted:?}, so a write to a \
                     directory it reads moved neither store_generation nor store_writes"
                );
                return Ok(entry.value);
            }
        }
        self.dot_variable_in(dotted, Some(memo), known.map(|held| held.class))
    }

    /// A speculative read has no activation for the callee. Match the
    /// memo against its program, and leave directory lookups and stale
    /// class answers to [`Interp::dot_variable_memoized`] on ordinary entry.
    #[cfg(feature = "adaptive")]
    pub(crate) fn adaptive_class(
        &mut self,
        program: ProgramId,
        memo: &Cell<Option<EnvMemo>>,
    ) -> Option<ObjRef> {
        let held = memo.get()?;
        let class = held.class?;
        (held.program == Some(program)
            && held.stamp == self.class_lookup_stamp
            && held.epoch == self.classes().epoch())
        .then_some(class)
    }

    /// Whether [`Interp::dot_variable_in`]'s directory steps still answer
    /// `value` for `dotted` as a directory's own item.
    fn env_entry_recomputed(&mut self, dotted: &[u8], value: ObjRef) -> bool {
        let bare = dotted.strip_prefix(b".").unwrap_or(dotted);
        if self.package_locals
            && let Some(program) = self.running_program()
            && !matches!(
                self.package_local_probe(program, bare),
                Ok(hash::DirectoryEntry::Absent)
            )
        {
            return false;
        }
        matches!(
            self.directory_read(
                &[EnvScope::Local, EnvScope::Environment],
                bare,
                &env_seam::Access::Resolve,
            ),
            Ok((hash::DirectoryEntry::Found(found), true)) if found == value
        )
    }

    /// The one body behind [`Interp::dot_variable`] and
    /// [`Interp::dot_variable_memoized`]: `known` is the class lookup's
    /// answer where a memo still holds it, and `memo` is filled with a fresh
    /// one.
    #[inline(never)]
    fn dot_variable_in(
        &mut self,
        dotted: &[u8],
        memo: Option<&Cell<Option<EnvMemo>>>,
        known: Option<Option<ObjRef>>,
    ) -> Result<ObjRef, Failure> {
        let bare = dotted.strip_prefix(b".").unwrap_or(dotted);
        let class = match known {
            Some(class) => class,
            None => {
                let class = self
                    .running_package_class(bare)
                    .or_else(|| self.rexx_package_class(bare));
                // Stamped after the lookup, which writes no package and no
                // class: `rexx_package_class` only fills its own cache.
                if let Some(memo) = memo {
                    memo.set(Some(EnvMemo {
                        program: self.running_program(),
                        stamp: self.class_lookup_stamp,
                        epoch: self.classes().epoch(),
                        class,
                        entry: None,
                    }));
                }
                class
            }
        };
        if let Some(class) = class {
            return Ok(class);
        }

        let generation = self.store_generation;
        let writes = self.store_writes;
        if self.package_locals
            && let Some(program) = self.running_program()
        {
            match self.package_local_symbol(program, bare)? {
                hash::DirectoryEntry::Found(found) => return Ok(found),
                hash::DirectoryEntry::Owed => {
                    return Err(Loud::environment_symbol(dotted).into());
                }
                hash::DirectoryEntry::Absent => {}
            }
        }

        match self.directory_read(
            &[EnvScope::Local, EnvScope::Environment],
            bare,
            &env_seam::Access::Resolve,
        )? {
            (hash::DirectoryEntry::Found(found), stored) => {
                // Kept only where nothing wrote a store during the search,
                // so the counters it is kept under are the ones it read.
                if stored
                    && let Some(memo) = memo
                    && let Some(mut held) = memo.get()
                    && held.class.is_none()
                    && generation == self.store_generation
                    && writes == self.store_writes
                    && self.package_security_manager().is_none()
                {
                    held.entry = Some(EnvEntry {
                        generation,
                        writes,
                        value: found,
                    });
                    memo.set(Some(held));
                }
                return Ok(found);
            }
            (hash::DirectoryEntry::Owed, _) => {
                return Err(Loud::environment_symbol(dotted).into());
            }
            (hash::DirectoryEntry::Absent, _) => {}
        }

        if let Some(found) = self.rexx_variable(bare)? {
            return Ok(found);
        }

        // The dotted name is built the same way on the route `VALUE` takes.
        Ok(self.text(dotted))
    }

    /// The class lookup for `program` rather than the running package:
    /// [`Interp::dot_variable`]'s order without the reflection names, which
    /// only an activation has.
    ///
    /// # Errors
    /// The condition a searched directory's `UNKNOWN` method raised, and
    /// [`Loud`] for an entry this crate does not build.
    pub(crate) fn class_in_program(
        &mut self,
        program: ProgramId,
        bare: &[u8],
    ) -> Result<Option<ObjRef>, Failure> {
        let data = self.program_data(program);
        if let Some(found) = data.and_then(|data| {
            data.classes
                .get(bare)
                .or_else(|| data.merged_public_classes.get(bare))
                .copied()
        }) {
            return Ok(Some(found));
        }
        let local = data.and_then(|data| data.local);
        if let Some(found) = self.rexx_package_class(bare) {
            return Ok(Some(found));
        }
        if let Some(local) = local {
            match self.package_local_entry(local, bare)? {
                hash::DirectoryEntry::Found(found) => return Ok(Some(found)),
                hash::DirectoryEntry::Owed => {
                    return Err(Loud::environment_entry(bare).into());
                }
                hash::DirectoryEntry::Absent => {}
            }
        }
        match self.directory_lookup(
            &[EnvScope::Local, EnvScope::Environment],
            bare,
            &env_seam::Access::Resolve,
        )? {
            hash::DirectoryEntry::Found(found) => Ok(Some(found)),
            hash::DirectoryEntry::Absent => Ok(None),
            hash::DirectoryEntry::Owed => Err(Loud::environment_entry(bare).into()),
        }
    }

    /// What the class finder answers for `bare`: the `REXX` package's class,
    /// then `.local`'s and `.environment`'s entry, with no program's own
    /// classes in the search.
    pub(crate) fn system_symbol(&mut self, bare: &[u8]) -> Option<ObjRef> {
        if let Some(found) = self.rexx_package_class(bare) {
            return Some(found);
        }
        match self.directory_lookup(
            &[EnvScope::Local, EnvScope::Environment],
            bare,
            &env_seam::Access::Resolve,
        ) {
            Ok(hash::DirectoryEntry::Found(found)) => Some(found),
            _ => None,
        }
    }

    /// The class an **unqualified** `::CLASS` directive's `SUBCLASS`,
    /// `INHERIT` or `METACLASS` keyword names, when the file's own directives
    /// do not declare it. A `ns:Name` target never comes here --
    /// `Interp::resolve_class_target` answers it from the namespace table
    /// instead.
    ///
    /// Fails with what a directory lookup raised, which a stored method or an
    /// `UNKNOWN` method there can.
    pub(crate) fn directive_class(
        &mut self,
        installing: ProgramId,
        upper: &[u8],
    ) -> Result<Option<ObjRef>, Failure> {
        // `findClass` on the installing package: its installed classes and then its
        // parents', then its merged public classes and then its parents' public
        // ones.
        let package = self.program_package(installing);
        if let Some(found) = self.chain_installed_class(package, upper) {
            return Ok(Some(found));
        }
        let data = package.and_then(|package| self.package_data(package));
        if let Some(found) = data.and_then(|data| data.merged_public_classes.get(upper)) {
            return Ok(Some(*found));
        }
        let parent = data.and_then(|data| data.parent);
        let local = data.and_then(|data| data.local);
        if let Some(found) = self.chain_public_class(parent, upper) {
            return Ok(Some(found));
        }
        // Then the REXX package's public classes, then
        // the package's own local directory, `.local` and `.environment`, the
        // first of them holding the name deciding. Uncached, because a
        // directive's target is resolved once. The search for a `::CLASS`
        // target does not ask the security manager.
        //
        // The directory model is built here even when the REXX package
        // answers, so that the bootstrap's first directive builds it. Built at
        // a later read, its allocations shift the heap for the rest of the
        // run: measured, `bench/programs/interpret.rex` +0.06% whole process,
        // all of it in malloc.
        let _ = self.environment_model();
        if let Some(found) = self.rexx_package_class_uncached(upper) {
            return Ok(Some(found));
        }
        let mut entry = match local {
            Some(local) => self.package_local_entry(local, upper)?,
            None => hash::DirectoryEntry::Absent,
        };
        if matches!(entry, hash::DirectoryEntry::Absent) {
            entry = self.directory_lookup(
                &[EnvScope::Local, EnvScope::Environment],
                upper,
                &env_seam::Access::Direct,
            )?;
        }
        // A name that answers an object which is not a class is 99.949.
        // For example, `::class k subclass rexxinfo`,
        // and `::class t subclass input`, `.INPUT` being `.local`'s stream.
        match entry {
            hash::DirectoryEntry::Absent => Ok(None),
            hash::DirectoryEntry::Found(found) if self.heap.is_class(found) => Ok(Some(found)),
            _ => Err(crate::error::Raised::not_a_valid_class(upper).into()),
        }
    }

    /// What the first of `scopes` whose directory holds `bare` answers for it.
    fn directory_lookup(
        &mut self,
        scopes: &[EnvScope],
        bare: &[u8],
        access: &env_seam::Access,
    ) -> Result<hash::DirectoryEntry, Failure> {
        self.directory_read(scopes, bare, access)
            .map(|(entry, _)| entry)
    }

    /// [`Interp::directory_lookup`], and whether the answer is a directory's
    /// own item rather than what a security manager or a stored method
    /// answered: see [`hash::directory_read`].
    fn directory_read(
        &mut self,
        scopes: &[EnvScope],
        bare: &[u8],
        access: &env_seam::Access,
    ) -> Result<(hash::DirectoryEntry, bool), Failure> {
        let key = hash::Key::new(self.hash_seed, bare);
        for &scope in scopes {
            match env_seam::admit(self, scope, bare, access)? {
                env_seam::Admission::Replaced(value) => {
                    return Ok((hash::DirectoryEntry::Found(value), false));
                }
                env_seam::Admission::Permitted(admitted) => {
                    let at = match scope {
                        EnvScope::Local => 0,
                        EnvScope::Environment => 1,
                    };
                    let (handle, view) = {
                        let model = self.environment_model();
                        (
                            env_seam::directory(&model.directories, admitted, scope),
                            model.views[at],
                        )
                    };
                    let (entry, stored, fresh) =
                        hash::directory_read(self, handle, key, view.as_ref())?;
                    if let Some(fresh) = fresh
                        && let Some(model) = self.environment.as_mut()
                    {
                        model.views[at] = Some(fresh);
                    }
                    match entry {
                        hash::DirectoryEntry::Absent => {}
                        entry => return Ok((entry, stored)),
                    }
                }
            }
        }
        Ok((hash::DirectoryEntry::Absent, false))
    }

    /// A class the running package's own directives installed, or one
    /// installed up its parent chain, then a public class its `::REQUIRES`
    /// directives imported, or one public up its parent chain -- the
    /// installed-class and public-class steps, the first two of the order.
    #[inline]
    fn running_package_class(&self, upper: &[u8]) -> Option<ObjRef> {
        let data = self.program_data(self.running_program()?)?;
        if let Some(found) = data.classes.get(upper) {
            return Some(*found);
        }
        if let Some(parent) = data.parent {
            return self.parent_class(parent, upper);
        }
        data.merged_public_classes.get(upper).copied()
    }

    /// [`Interp::running_package_class`] past a package with a parent: its
    /// installed classes up the chain, then its merged ones, then the public
    /// ones up the chain.
    #[cold]
    #[inline(never)]
    fn parent_class(&self, parent: ObjRef, upper: &[u8]) -> Option<ObjRef> {
        if let Some(found) = self.chain_installed_class(Some(parent), upper) {
            return Some(found);
        }
        let data = self.program_data(self.running_program()?)?;
        if let Some(found) = data.merged_public_classes.get(upper) {
            return Some(*found);
        }
        self.chain_public_class(Some(parent), upper)
    }

    /// A package's own local environment directory entry for `bare`, by the
    /// name's bytes: the package-local lookup of the class search, the step
    /// between the REXX package's public classes and `.local`.
    #[inline(never)]
    pub(crate) fn package_local_entry(
        &mut self,
        local: ObjRef,
        bare: &[u8],
    ) -> Result<hash::DirectoryEntry, Failure> {
        let view = match self.package_local_view {
            Some((held, view)) if held == local => Some(view),
            _ => None,
        };
        let (entry, fresh) = hash::package_local_get(
            self,
            local,
            hash::Key::new(self.hash_seed, bare),
            view.as_ref(),
        )?;
        if let Some(fresh) = fresh {
            self.package_local_view = Some((local, fresh));
        }
        Ok(entry)
    }

    /// [`Interp::package_local_entry`] for `program`'s own local, answering a
    /// repeat of the last miss without a probe while no hash store has been
    /// written since.
    fn package_local_symbol(
        &mut self,
        program: ProgramId,
        bare: &[u8],
    ) -> Result<hash::DirectoryEntry, Failure> {
        let miss = &self.package_local_miss;
        if miss.program == Some(program)
            && miss.generation == self.store_generation
            && miss.writes == self.store_writes
            && miss.name == bare
        {
            debug_assert!(
                matches!(
                    unshared!(self, self.package_local_probe(program, bare)),
                    Ok(hash::DirectoryEntry::Absent)
                ),
                "the package local miss memo answered {bare:?} absent, so a write to the \
                 local's store moved neither store_generation nor store_writes"
            );
            return Ok(hash::DirectoryEntry::Absent);
        }
        let entry = self.package_local_probe(program, bare)?;
        if matches!(entry, hash::DirectoryEntry::Absent) {
            let miss = &mut self.package_local_miss;
            miss.program = Some(program);
            miss.generation = self.store_generation;
            miss.writes = self.store_writes;
            miss.name.clear();
            miss.name.extend_from_slice(bare);
        }
        Ok(entry)
    }

    fn package_local_probe(
        &mut self,
        program: ProgramId,
        bare: &[u8],
    ) -> Result<hash::DirectoryEntry, Failure> {
        match self.program_data(program).and_then(|data| data.local) {
            Some(local) => self.package_local_entry(local, bare),
            None => Ok(hash::DirectoryEntry::Absent),
        }
    }

    /// A public class of the interpreter's own package: step 4 of the documented
    /// environment-symbol search order (`rexxpg` `classes.xml:838`) and the
    /// step the class search takes between a package's imports and its own
    /// local.
    #[inline]
    pub(crate) fn rexx_package_class(&mut self, upper: &[u8]) -> Option<ObjRef> {
        if let Some(&hit) = self.rexx_class_cache.get(upper) {
            debug_assert_eq!(
                Some(hit),
                unshared!(self, self.rexx_package_class_uncached(upper)),
                "the .NAME cache answered {upper:?} with a class the search no longer finds, so \
                 some table this cache is derived from was mutated without \
                 Interp::invalidate_rexx_class_cache"
            );
            return Some(hit);
        }
        let found = self.rexx_package_class_uncached(upper)?;
        // Only a hit is cached. A miss must stay a miss: a later `::CLASS`
        // install or a `~addPackage` can turn one into a hit, and a cached
        // miss would outlive that where a cached hit is invalidated with the
        // table it came from.
        self.rexx_class_cache.insert(upper.into(), found);
        Some(found)
    }

    /// [`Interp::rexx_package_class`]'s own search, with no cache in front of
    /// it. Kept separate so the cache's debug assertion has something to
    /// compare against.
    #[inline(never)]
    fn rexx_package_class_uncached(&mut self, upper: &[u8]) -> Option<ObjRef> {
        if let Some(found) = self
            .rexx_package
            .and_then(|rexx| self.package_data(rexx))
            .and_then(|data| data.public_classes.get(upper))
        {
            return Some(*found);
        }
        self.classes().lookup_upper(upper)
    }

    /// Drops every cached `.NAME` answer.
    pub(crate) fn invalidate_rexx_class_cache(&mut self) {
        self.class_lookup_stamp += 1;
        self.rexx_class_cache.clear();
    }

    /// `Package~local`: the package's own environment directory, allocated on
    /// the first ask.
    pub(crate) fn package_local(&mut self, package: ObjRef) -> ObjRef {
        if let Some(found) = self.package_data(package).and_then(|data| data.local) {
            return found;
        }
        self.roots.activity_mut().push_temp(package);
        let directory = hash::new_directory(self, 0).expect("Directory is not an abstract class");
        if let Some(data) = self.package_data_mut(package) {
            data.local = Some(directory);
        }
        self.package_locals = true;
        directory
    }

    /// The `.local` entries built before any program runs: the command-line
    /// words, then the streams and monitors, and the session queue, each
    /// stored as it is built. A new instance of the library's `LocalServer`
    /// builds the same streams, monitors and queue.
    ///
    /// **Here rather than when the directory is built**, because the library
    /// program evaluates `.environment` while it installs, before it has
    /// declared `Stream`. Each write replaces an owed entry in place, so the
    /// order is fixed whatever order these are built in.
    ///
    /// **Through the package publics, not the class registry.** A `::CLASS`
    /// directive calls `define_unregistered_class`, which by its own contract
    /// records the class "without registering the name", so
    /// `classes().lookup("Stream")` never finds the one the library program
    /// declared.
    ///
    /// **No panic on a miss, at any step.** A step that cannot build its
    /// entry leaves that entry and every later one owed.
    pub(crate) fn mint_local_directory(&mut self) -> bool {
        let frame = self.roots.activity_mut().push_frame();
        let complete = self.mint_local_entries();
        self.roots.activity_mut().pop_frame(frame);
        complete
    }

    /// [`Interp::mint_local_directory`]'s steps, inside its root frame.
    /// Answers false when a step leaves that and later entries owed.
    fn mint_local_entries(&mut self) -> bool {
        // **`Body::array`, not `.Array~of`'s shape** -- measured, a
        // `.SYSCARGS` built from no words answers `~dimension` `0` as
        // `.array~new` does, where `.array~of()` answers `1`.
        let stored = match self.command_words_base {
            Some(base) => {
                let mut slots: Vec<Option<ObjRef>> = Vec::with_capacity(self.command_words.len());
                if !self.command_words.is_empty() {
                    slots.resize(base.saturating_sub(1), None);
                }
                for at in 0..self.command_words.len() {
                    let word = std::mem::take(&mut self.command_words[at]);
                    let text = self.text(&word);
                    self.roots.activity_mut().push_temp(text);
                    slots.push(Some(text));
                    self.command_words[at] = word;
                }
                let arguments = self.alloc_charged(BehaviourId::ARRAY, Body::array(slots));
                self.roots.activity_mut().push_temp(arguments);
                self.set_directory_entry(EnvScope::Local, b"SYSCARGS", arguments)
            }
            None => self.remove_directory_entry(EnvScope::Local, b"SYSCARGS"),
        };
        if stored.is_err() {
            return false;
        }
        let Some(stream_class) = self.rexx_package_class(b"STREAM") else {
            return false;
        };
        for (name, which) in [
            (b"STDIN".as_slice(), correxxt_core::StandardStream::In),
            (b"STDOUT".as_slice(), correxxt_core::StandardStream::Out),
            (b"STDERR".as_slice(), correxxt_core::StandardStream::Err),
        ] {
            let Ok(built) = crate::dispatch::stream::standard_stream(self, stream_class, which)
            else {
                return false;
            };
            if name == b"STDERR".as_slice() {
                self.bootstrap_stderr = Some(built);
            }
            if name == b"STDOUT".as_slice() {
                self.bootstrap_stdout = Some(built);
            }
            if self
                .set_directory_entry(EnvScope::Local, name, built)
                .is_err()
            {
                return false;
            }
        }
        let Some(monitor_class) = self.rexx_package_class(b"MONITOR") else {
            return false;
        };
        for (name, over, rendered) in [
            (
                b"INPUT".as_slice(),
                b"STDIN".as_slice(),
                "The INPUT monitor",
            ),
            (
                b"DEBUGINPUT".as_slice(),
                b"INPUT".as_slice(),
                "The DEBUG INPUT monitor",
            ),
            (
                b"OUTPUT".as_slice(),
                b"STDOUT".as_slice(),
                "The OUTPUT monitor",
            ),
            (
                b"ERROR".as_slice(),
                b"STDERR".as_slice(),
                "The ERROR monitor",
            ),
            (
                b"TRACEOUTPUT".as_slice(),
                b"ERROR".as_slice(),
                "The TRACE OUTPUT monitor",
            ),
        ] {
            let Ok(Some(target)) = self.local_route(over) else {
                return false;
            };
            let caller = self.caller();
            let Ok(Some(built)) =
                self.send_message(monitor_class, b"NEW", None, &[Some(target)], caller)
            else {
                return false;
            };
            self.roots.activity_mut().push_temp(built);
            if let Some(object) = self.heap.get_mut(built)
                && let Body::Instance { name: held, .. } = &mut object.body
            {
                *held = Some(rendered.as_bytes().into());
            }
            if self
                .set_directory_entry(EnvScope::Local, name, built)
                .is_err()
            {
                return false;
            }
        }
        let Some(queue_class) = self.rexx_package_class(b"REXXQUEUE") else {
            return false;
        };
        let session = self.text(b"SESSION");
        self.roots.activity_mut().push_temp(session);
        let caller = self.caller();
        let Ok(Some(queue)) =
            self.send_message(queue_class, b"NEW", None, &[Some(session)], caller)
        else {
            return false;
        };
        self.roots.activity_mut().push_temp(queue);
        self.set_directory_entry(EnvScope::Local, b"STDQUE", queue)
            .is_ok()
    }

    /// Writes `name` into `scope`'s directory, through the same seam a read
    /// passes: `VALUE(name, new, '')`, whose empty selector names
    /// `.environment` itself, and [`Interp::mint_local_directory`].
    pub(crate) fn set_directory_entry(
        &mut self,
        scope: EnvScope,
        name: &[u8],
        value: ObjRef,
    ) -> Result<(), Failure> {
        let handle = self.writable_directory(scope, name)?;
        hash::directory_put(self, handle, name, value)
    }

    /// Removes `name` from `scope`'s directory, through the seam
    /// [`Interp::set_directory_entry`] writes through.
    fn remove_directory_entry(&mut self, scope: EnvScope, name: &[u8]) -> Result<(), Failure> {
        let handle = self.writable_directory(scope, name)?;
        hash::directory_remove(self, handle, name)
    }

    /// `scope`'s directory, admitted for a write of `name`.
    fn writable_directory(&mut self, scope: EnvScope, name: &[u8]) -> Result<ObjRef, Failure> {
        // A write the manager never sees: `VALUE(name, new, 'ENVIRONMENT')`
        // puts into the directory directly.
        let admitted = match env_seam::admit(self, scope, name, &env_seam::Access::Direct)? {
            env_seam::Admission::Permitted(admitted) => admitted,
            env_seam::Admission::Replaced(_) => unreachable!("a direct access is never replaced"),
        };
        let model = self.environment_model();
        Ok(env_seam::directory(&model.directories, admitted, scope))
    }

    /// the names the interpreter answers out of the running activation rather
    /// than out of a directory.
    fn rexx_variable(&mut self, bare: &[u8]) -> Result<Option<ObjRef>, Failure> {
        let table = match bare {
            b"METHODS" => PackageTable::UnattachedMethods,
            b"ROUTINES" => PackageTable::Routines,
            b"RESOURCES" => PackageTable::Resources,
            _ => return Ok(self.activation_variable(bare)),
        };
        match self.running_program() {
            Some(program) => self.program_string_table(program, table),
            None => Ok(None),
        }
    }

    /// [`Interp::rexx_variable`]'s names answered out of the running
    /// activation itself.
    fn activation_variable(&mut self, bare: &[u8]) -> Option<ObjRef> {
        match bare {
            // `clause_state.line()` is the same quantity `SIGL` reads and
            // carries the same `INTERPRET` rule: the enclosing clause's line,
            // not the fragment's. Answering `None` before any command has run
            // is what makes `.RS` render as its own name: `dot_variable`'s tail
            // falls back to the name's text, which is what an unset return
            // status renders as: `say.rs` ahead of every command prints `.RS`,
            // and 1 after one that failed.
            b"RS" => {
                let rs = self.activation().rs?;
                Some(self.text(rs.to_string().as_bytes()))
            }
            b"LINE" => Some(self.counted(self.activity.clause_state.line())),
            b"CONTEXT" => Some(self.context_object()),
            _ => None,
        }
    }

    /// `.METHODS`/`.ROUTINES`/`.RESOURCES`: a `StringTable` when the running
    /// package declares at least one directive of that kind, and nothing at
    /// all when it declares none.
    pub(crate) fn package_string_table(
        &mut self,
        package: ObjRef,
        kind: PackageTable,
    ) -> Result<Option<ObjRef>, Failure> {
        self.build_package_string_table(package, kind, false)
    }

    /// [`Interp::package_string_table`] of `program`'s own package.
    pub(crate) fn program_string_table(
        &mut self,
        program: ProgramId,
        kind: PackageTable,
    ) -> Result<Option<ObjRef>, Failure> {
        let package = self.held_package_object(Package::Program(program));
        self.package_string_table(package, kind)
    }

    /// The program package whose `.ROUTINES` table `table` is. A copy's table
    /// is not here: no code runs in a copy, so no `.ROUTINES` names it.
    pub(crate) fn routines_table_package(&self, table: ObjRef) -> Option<ObjRef> {
        if !self.routines_tables {
            return None;
        }
        self.programs.packages().find(|package| {
            self.package_data(*package)
                .is_some_and(|data| data.tables[PackageTable::Routines.index()] == Some(table))
        })
    }

    /// [`Interp::package_string_table`] for a caller that is about to write an
    /// entry into it, which builds the table even when the program's own
    /// directives declare none of that kind.
    pub(crate) fn package_string_table_for_write(
        &mut self,
        package: ObjRef,
        kind: PackageTable,
    ) -> Result<Option<ObjRef>, Failure> {
        self.build_package_string_table(package, kind, true)
    }

    fn build_package_string_table(
        &mut self,
        package: ObjRef,
        kind: PackageTable,
        force: bool,
    ) -> Result<Option<ObjRef>, Failure> {
        let Some(data) = self.package_data(package) else {
            return Ok(None);
        };
        if let Some(found) = data.tables[kind.index()] {
            return Ok(Some(found));
        }
        // A copy of the REXX package has no directives, and gets a table only
        // for a write, which is where `~addRoutine` files its routines.
        let source = match data.program {
            Some(program) if !self.untranslated.contains(&program) => {
                let source = self.programs.get(program);
                debug_assert!(
                    source.is_some(),
                    "{program:?} was freed while its package was held"
                );
                let Some(source) = source else {
                    return Err(Loud::unknown_receiver("a package whose program was freed").into());
                };
                Some(std::rc::Rc::clone(source))
            }
            _ => None,
        };
        let entries = match (data.program, &source) {
            (Some(program), Some(source)) => package_table_entries(program, source, kind),
            _ => Vec::new(),
        };
        if entries.is_empty() && !force {
            return Ok(None);
        }
        // The table is rooted before anything it will hold is allocated, and
        // each value goes into it as soon as it exists: `alloc_with` collects
        // before it allocates.
        self.roots.activity_mut().push_temp(package);
        let table = crate::dispatch::hash::new_string_table(self)?;
        let data = self
            .package_data_mut(package)
            .expect("the package read above is rooted and keeps its data");
        data.tables[kind.index()] = Some(table);
        self.routines_tables |= kind == PackageTable::Routines;
        let frame = self.roots.activity_mut().push_frame();
        for (name, value) in entries {
            let value = match value {
                TableValue::Instance {
                    class: id,
                    site,
                    declared: (program, directive),
                    routine,
                } => {
                    let installed = crate::InstalledRoutine { program, directive };
                    // The first `::ROUTINE` bound to a library procedure is the
                    // one object that procedure has. A later directive's
                    // routine, and any directive's bound to an internal
                    // package's routine, is an object of its own like any other
                    // directive's.
                    if let Some(code) = routine
                        .then(|| self.shared_library_routine_code(installed))
                        .flatten()
                    {
                        let object = self.library_routine_object(code);
                        self.routine_objects.insert(installed, object);
                        object
                    } else {
                        let class = self
                            .classes()
                            .lookup(id)
                            .expect("every TableValue::Instance names a native class");
                        let object = self.native_instance(class);
                        self.attach_annotations(object, site);
                        // `entries` is empty unless `source` is this program's.
                        let method = source.as_ref().filter(|_| !routine).map(|source| {
                            let method =
                                self.unattached_method_id(program, source, directive, &name);
                            self.executable_objects.insert(method, object);
                            method
                        });
                        self.record_executable(
                            object,
                            crate::ExecutableRecord {
                                source: crate::ExecutableSource::Directive { program, directive },
                                installed: method,
                                routine: routine.then_some((program, directive)),
                                owns_installed: false,
                            },
                        )
                        .expect("the package whose table this is holds its program");
                        if routine {
                            self.routine_objects.insert(installed, object);
                        }
                        object
                    }
                }
                TableValue::Lines(lines) => self.line_array(&lines),
            };
            self.roots.activity_mut().push_temp(value);
            if let Err(failure) = crate::dispatch::hash::directory_put(self, table, &name, value) {
                self.roots.activity_mut().pop_frame(frame);
                return Err(failure);
            }
        }
        self.roots.activity_mut().pop_frame(frame);
        Ok(Some(table))
    }

    /// A fresh `StringTable` holding `entries`, put in name order: the copy
    /// the package's class and routine listings answer, which a program can
    /// ask everything a `.StringTable~new` answers.
    pub(crate) fn string_table_of(
        &mut self,
        mut entries: Vec<(Box<[u8]>, ObjRef)>,
    ) -> Result<ObjRef, Failure> {
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let frame = self.roots.activity_mut().push_frame();
        for (_, value) in &entries {
            self.roots.activity_mut().push_temp(*value);
        }
        let table = crate::dispatch::hash::new_string_table(self)?;
        self.roots.activity_mut().push_temp(table);
        for (name, value) in entries {
            let index = self.text(&name);
            self.roots.activity_mut().push_temp(index);
            crate::dispatch::hash::store_insert(self, table, index, value)?;
        }
        self.roots.activity_mut().pop_frame(frame);
        self.roots.activity_mut().push_temp(table);
        Ok(table)
    }

    /// A fresh `Array` holding `items` in the order given.
    pub(crate) fn object_array(&mut self, items: Vec<ObjRef>) -> ObjRef {
        let frame = self.roots.activity_mut().push_frame();
        for item in &items {
            self.roots.activity_mut().push_temp(*item);
        }
        let slots: Vec<Option<ObjRef>> = items.into_iter().map(Some).collect();
        let array = self.alloc_charged(BehaviourId::ARRAY, Body::array(slots));
        self.roots.activity_mut().pop_frame(frame);
        self.roots.activity_mut().push_temp(array);
        array
    }

    /// [`Interp::routine_object`] for a directive that is known to have one.
    ///
    /// # Errors
    /// What building the package's `.ROUTINES` table raised.
    pub(crate) fn directive_routine_object(
        &mut self,
        installed: crate::InstalledRoutine,
    ) -> Result<ObjRef, Failure> {
        Ok(self
            .routine_object(installed)?
            .expect("a package's .ROUTINES table holds an object for each of its routines"))
    }

    /// The one `Routine` object standing for `installed`.
    pub(crate) fn routine_object(
        &mut self,
        installed: crate::InstalledRoutine,
    ) -> Result<Option<ObjRef>, Failure> {
        if let Some(found) = self.routine_objects.get(&installed).copied() {
            return Ok(Some(found));
        }
        self.program_string_table(installed.program, PackageTable::Routines)?;
        Ok(self.routine_objects.get(&installed).copied())
    }

    /// One `::RESOURCE`'s body as the `Array` of strings `.RESOURCES` holds.
    fn line_array(&mut self, lines: &[Vec<u8>]) -> ObjRef {
        let mut slots = Vec::with_capacity(lines.len());
        for line in lines {
            let text = self.text(line);
            self.roots.activity_mut().push_temp(text);
            slots.push(Some(text));
        }
        let array = self.alloc_charged(BehaviourId::ARRAY, Body::array(slots));
        self.roots.activity_mut().push_temp(array);
        array
    }

    /// `.CONTEXT`: the object is built on the first ask and kept in the
    /// activation's own field.
    fn context_object(&mut self) -> ObjRef {
        self.context_object_at(0).unwrap_or_else(|| {
            let class = self.environment_model().context;
            self.native_instance(class)
        })
    }

    /// A `RexxContext` no activation answers for, which is what an
    /// `INTERPRET` fragment's has become by the time its frame is read.
    pub(crate) fn ended_context_object(&mut self) -> ObjRef {
        let class = self.environment_model().context;
        self.native_instance(class)
    }

    /// [`Interp::context_object`] for the activation at `depth`, which
    /// `RexxContext~stackFrames` needs: the frame builder asks for the context
    /// object, so **building a frame creates the context object of an
    /// activation that never asked for one**. For example, every frame of a
    /// four-frame stack answers `~context~class~id` `RexxContext` in a program
    /// where only the innermost ever named `.context`.
    pub(crate) fn context_object_at(&mut self, depth: usize) -> Option<ObjRef> {
        if let Some(found) = self.frame_at(depth)?.context_object {
            return Some(found);
        }
        let class = self.environment_model().context;
        let object = self.native_instance(class);
        self.frame_at_mut(depth)?.context_object = Some(object);
        Some(object)
    }

    /// An instance of `class` with no entries, rendered the way a default
    /// object name is.
    pub(crate) fn native_instance(&mut self, class: ObjRef) -> ObjRef {
        let rendered = default_object_name(self.classes().id_string(class));
        let object = self.alloc_with(
            BehaviourId::OBJECT,
            Body::Native(Box::new(NativeObject::new(class, rendered))),
        );
        self.roots.activity_mut().push_temp(object);
        object
    }

    /// The entry `index` names on a `Body::Native` `Directory` or
    /// `StringTable`, or `.nil`.
    pub(crate) fn hash_entry_read(&mut self, receiver: ObjRef, index: &[u8]) -> ObjRef {
        self.native_entry(receiver, index).unwrap_or(ObjRef::NIL)
    }

    /// Stores `item` under `index` on a `Directory` or a `StringTable`.
    pub(crate) fn hash_entry_write(
        &mut self,
        receiver: ObjRef,
        index: &[u8],
        item: ObjRef,
    ) -> Result<(), Failure> {
        let Some(object) = self.heap.get_mut(receiver) else {
            return Err(Loud::unknown_receiver("a value whose object is no longer live").into());
        };
        let Body::Native(native) = &mut object.body else {
            return Err(crate::Raised::receiver_kind("MapCollection").into());
        };
        native.set_entry(index, item);
        Ok(())
    }

    /// [`crate::dispatch::hash::store_indexes`], reachable from this module.
    fn store_indexes(&mut self, object: ObjRef) -> Vec<ObjRef> {
        crate::dispatch::hash::store_indexes(self, object)
    }

    /// [`crate::dispatch::hash::store_item`], reachable from this module.
    fn store_item(&mut self, object: ObjRef, index: ObjRef) -> Option<ObjRef> {
        crate::dispatch::hash::store_item(self, object, index)
    }

    /// One entry of a string-keyed table, by the key the caller holds.
    pub(crate) fn native_entry(&mut self, object: ObjRef, index: &[u8]) -> Option<ObjRef> {
        match &self.heap.get(object)?.body {
            Body::Native(native) => native.entry(index),
            Body::Instance { pools, .. } if let Some(scope) = self.message_entry_scope(object) => {
                pools.get(scope, index)
            }
            Body::Instance { .. } => {
                for held in self.store_indexes(object) {
                    if self.to_text(held).as_ref() == index {
                        return self.store_item(object, held);
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Stores one entry on a `Body::Native` or a `Message` subclass instance,
    /// and does nothing for a receiver that is neither.
    pub(crate) fn set_native_entry(&mut self, object: ObjRef, index: &[u8], value: ObjRef) {
        #[cfg(test)]
        NATIVE_ENTRY_WRITES.with(|writes| {
            let (all, dead) = writes.get();
            writes.set((all + 1, dead + u64::from(self.heap.peek(object).is_none())));
        });
        if let Some(held) = self.heap.get_mut(object)
            && let Body::Native(native) = &mut held.body
        {
            native.set_entry(index, value);
        } else {
            self.set_message_subclass_entry(object, index, value);
        }
    }

    /// [`Interp::set_native_entry`] for a `Message` subclass instance, out of
    /// line so that the `Body::Native` write stays as small as it was.
    #[cold]
    #[inline(never)]
    fn set_message_subclass_entry(&mut self, object: ObjRef, index: &[u8], value: ObjRef) {
        if let Some(scope) = self.message_entry_scope(object) {
            self.set_pool_variable(object, scope, index, value);
        }
    }

    /// Removes one entry from a `Body::Native` or a `Message` subclass
    /// instance, and does nothing for a receiver that is neither.
    pub(crate) fn remove_native_entry(&mut self, object: ObjRef, index: &[u8]) {
        let scope = self.message_entry_scope(object);
        match self.heap.get_mut(object).map(|held| &mut held.body) {
            Some(Body::Native(native)) => native.remove_entry(index),
            Some(Body::Instance { pools, .. }) => {
                if let Some(scope) = scope {
                    pools.clear(scope, index);
                }
            }
            _ => {}
        }
    }

    /// Which of the two directories this model built `directory` is, or `None`
    /// for any other object.
    fn directory_scope(&mut self, directory: ObjRef) -> Option<EnvScope> {
        let model = self.environment_model();
        env_seam::which(&model.directories, directory)
    }

    /// Whether `object` holds an entry this crate does not build. Only
    /// `.environment` and `.local` hold such entries.
    pub(crate) fn holds_unbuilt_entry(&mut self, object: ObjRef) -> bool {
        self.directory_scope(object).is_some() && hash::holds_owed_entry(self, object)
    }

    /// The program whose directives and installed classes a `.NAME` resolves
    /// against -- the running activation's own.
    pub(crate) fn running_program(&self) -> Option<ProgramId> {
        self.running_activation().map(|frame| frame.program_id)
    }
}

/// A compiled `.NAME` read's last class answer: see
/// [`Interp::dot_variable_memoized`].
#[derive(Copy, Clone)]
pub(crate) struct EnvMemo {
    program: Option<ProgramId>,
    stamp: u64,
    epoch: correxxt_classes::Epoch,
    class: Option<ObjRef>,
    /// The directory item the search found past a class lookup that found
    /// none.
    entry: Option<EnvEntry>,
}

/// An environment symbol's directory item, kept while the hash stores'
/// counters stand where they stood when it was read: see
/// [`Interp::dot_variable_memoized`]. The counters are interpreter-wide, so a
/// write to any hash store drops the entry, not only a write to a directory
/// the search read; the read then takes the full search again.
#[derive(Copy, Clone)]
pub(crate) struct EnvEntry {
    generation: u64,
    writes: u64,
    value: ObjRef,
}

/// The [`correxxt_core::RootSet::add_global`] key one package object is held
/// under.
fn package_root_key(package: Package) -> String {
    match package {
        Package::Rexx => "the REXX package".to_string(),
        Package::Program(id) => format!("the package of program {id}"),
    }
}

/// What `kind`'s table holds for `program`, keyed as the table keys it.
fn package_table_entries(
    id: ProgramId,
    program: &correxxt_parse::Program,
    kind: PackageTable,
) -> Vec<(Vec<u8>, TableValue)> {
    let unattached_method = |name: &[u8], index: usize| TableValue::Instance {
        class: "Method",
        site: Annotated::Unattached(id, name.into()),
        declared: (id, index),
        routine: false,
    };
    let mut entries = Vec::new();
    let mut seen_class = false;
    for (index, directive) in program.directives.iter().enumerate() {
        // A synthetic directive is in no package table either -- `install.rs`'s
        // `Interp::install_directives` carries the rule and what asserts it.
        if directive.clause_span.is_empty() {
            continue;
        }
        let unattached = !seen_class;
        match &directive.kind {
            correxxt_parse::DirectiveKind::Class(_) => seen_class = true,
            correxxt_parse::DirectiveKind::Method(method)
                if unattached && kind == PackageTable::UnattachedMethods =>
            {
                let upper = method.name.to_ascii_uppercase();
                // `ATTRIBUTE` files an accessor pair, the plain name and that
                // name with `=`. Measured, `::method z attribute` puts `Z`
                // and `Z=` in `.METHODS`; that spelling is filed as an
                // attribute getter and setter pair.
                if method.attribute {
                    let setter = crate::accessor_setter_name(&upper);
                    let value = unattached_method(&setter, index);
                    entries.push((setter, value));
                }
                let value = unattached_method(&upper, index);
                entries.push((upper, value));
            }
            correxxt_parse::DirectiveKind::Attribute(attribute)
                if unattached && kind == PackageTable::UnattachedMethods =>
            {
                let upper = attribute.name.to_ascii_uppercase();
                let setter = crate::accessor_setter_name(&upper);
                // The same split `Interp::install_attribute` makes over the
                // same field, because the getter and the setter here are the
                // ones it installs, under the same names. Measured,
                // `::attribute zz` puts `ZZ` and `ZZ=` in `.METHODS`,
                // `::attribute zz get` puts `ZZ` alone and `::attribute zz
                // set` puts `ZZ=` alone.
                match attribute.style {
                    correxxt_parse::AttributeStyle::Both => {
                        let getter_value = unattached_method(&upper, index);
                        let setter_value = unattached_method(&setter, index);
                        entries.push((upper, getter_value));
                        entries.push((setter, setter_value));
                    }
                    correxxt_parse::AttributeStyle::Get => {
                        let value = unattached_method(&upper, index);
                        entries.push((upper, value));
                    }
                    correxxt_parse::AttributeStyle::Set => {
                        let value = unattached_method(&setter, index);
                        entries.push((setter, value));
                    }
                }
            }
            correxxt_parse::DirectiveKind::Constant(constant)
                if unattached && kind == PackageTable::UnattachedMethods =>
            {
                // One getter, filed among the
                // instance methods. Measured, `::constant sep
                // '/'` leaves `.methods~items` `1`.
                let upper = constant.name.to_ascii_uppercase();
                let value = unattached_method(&upper, index);
                entries.push((upper, value));
            }
            correxxt_parse::DirectiveKind::Routine(routine) if kind == PackageTable::Routines => {
                // Both access scopes, not the public ones alone: `.ROUTINES`
                // has all routines and `publicRoutines` is a second
                // table nothing here reads. Measured, a file with one `PUBLIC`
                // and one plain `::ROUTINE` leaves `.routines~items` `2`.
                entries.push((
                    routine.name.to_ascii_uppercase(),
                    TableValue::Instance {
                        class: "Routine",
                        site: Annotated::Routine(id, index),
                        declared: (id, index),
                        routine: true,
                    },
                ));
            }
            correxxt_parse::DirectiveKind::Resource(resource)
                if kind == PackageTable::Resources =>
            {
                let lines = resource
                    .lines
                    .iter()
                    .map(|span| {
                        program
                            .source
                            .span_bytes(span.clone())
                            .expect("a resource body line is a span of its own program's source")
                            .to_vec()
                    })
                    .collect();
                entries.push((resource.name.to_ascii_uppercase(), TableValue::Lines(lines)));
            }
            _ => {}
        }
    }
    entries
}

/// The owning class's id with an article in front, `an` before a vowel and
/// `a` otherwise.
pub(crate) fn default_object_name(id: impl AsRef<[u8]>) -> Vec<u8> {
    let id = id.as_ref();
    let vowel = id.first().is_some_and(|byte| b"aeiouAEIOU".contains(byte));
    let article = if vowel { "an " } else { "a " };
    [article.as_bytes(), id].concat()
}

#[cfg(test)]
thread_local! {
    /// How many [`Interp::set_native_entry`] writes this thread made, and how
    /// many of them to a handle naming no live object.
    static NATIVE_ENTRY_WRITES: std::cell::Cell<(u64, u64)> =
        const { std::cell::Cell::new((0, 0)) };
}

/// [`NATIVE_ENTRY_WRITES`]'s counts: every write, then those to a dead
/// handle.
#[cfg(test)]
pub(crate) fn native_entry_writes() -> (u64, u64) {
    NATIVE_ENTRY_WRITES.with(std::cell::Cell::get)
}

#[cfg(test)]
mod tests;
