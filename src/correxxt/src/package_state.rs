//! The state a `Package` object holds in its own body.

use correxxt_core::{ObjRef, PackageFields, PackageState, SomePackageFields};

use correxxt_core::NameMap;
use rustc_hash::FxHashMap;
use std::sync::Arc;

use crate::options::PackageOptions;
use crate::plan::{Package, ProgramHold, ProgramId};
use crate::{Interp, MergedRoutine};

/// One package's fields. A copy is a field copy holding the same program.
#[derive(Clone, Debug, Default)]
pub(crate) struct PackageData {
    /// The program the package was compiled from, `None` for the REXX
    /// package. Every copy of a package holds the same one.
    pub(crate) program: Option<ProgramId>,
    /// What keeps [`PackageData::program`] loaded, `None` for the REXX
    /// package. Every copy holds it.
    pub(crate) hold: Option<ProgramHold>,
    /// What `::OPTIONS` directives and `Package~options` writes left on the
    /// package, `None` where neither has.
    pub(crate) options: Option<PackageOptions>,
    /// The package's initial settings, entered at the first change.
    pub(crate) initial_options: Option<PackageOptions>,
    /// The security manager the package carries, which the
    /// `setSecurityManager` setters write.
    pub(crate) security_manager: Option<ObjRef>,
    /// Every `::ROUTINE` the program installs and every routine `~addRoutine`
    /// files, by upcased name.
    pub(crate) routines: FxHashMap<Box<[u8]>, MergedRoutine>,
    /// Whether a program has written the package's `.ROUTINES` table, whose
    /// entries routine lookups read in place of [`PackageData::routines`]
    /// from then on.
    pub(crate) routines_written: bool,
    /// `publicRoutines`: the subset of [`PackageData::routines`] a
    /// `::ROUTINE ... PUBLIC` filed.
    pub(crate) public_routines: FxHashMap<Box<[u8]>, MergedRoutine>,
    /// The imported routines: every `::REQUIRES ... LIBRARY`'s library
    /// routines, then each `::REQUIRES`'s public and imported routines, a name
    /// keeping its first entry (the library and required merges).
    pub(crate) merged_public_routines: FxHashMap<Box<[u8]>, MergedRoutine>,
    /// The classes the package's `::CLASS` directives and
    /// `~addClass` installed, by uppercased name. The package tables and
    /// copies of the heap share the spelling alone, never the binding.
    pub(crate) classes: NameMap<Arc<[u8]>, ObjRef>,
    /// The public ones among them, a second table beside
    /// [`PackageData::classes`] and not a flag on its entries.
    pub(crate) public_classes: NameMap<Arc<[u8]>, ObjRef>,
    /// The imported classes, merged alongside the routines above.
    pub(crate) merged_public_classes: NameMap<Box<[u8]>, ObjRef>,
    /// The packages `::REQUIRES ... NAMESPACE` directives registered, under
    /// the upcased qualifier.
    pub(crate) namespaces: FxHashMap<Box<[u8]>, ObjRef>,
    /// The `Directory` `Package~local` answers, built on first ask.
    pub(crate) local: Option<ObjRef>,
    /// The packages it imports, in the order they were added.
    pub(crate) imports: Vec<ObjRef>,
    /// The package a routine or class lookup that misses
    /// this one's own tables walks next.
    pub(crate) parent: Option<ObjRef>,
    /// The `Routine` object standing for the program's main section.
    pub(crate) main_routine: Option<ObjRef>,
    /// The `.METHODS`, `.ROUTINES` and `.RESOURCES` tables, by
    /// [`PackageTable::index`](crate::environment::PackageTable::index), each built on first ask.
    pub(crate) tables: [Option<ObjRef>; 3],
    /// The value each `::CONSTANT` accessor answers, by declaring directive.
    pub(crate) constants: FxHashMap<usize, ObjRef>,
    /// The package of each other program's `::ROUTINE` a call site of this
    /// program keeps, with how many sites keep one of its routines: the
    /// instruction holds the routine it keeps ([`Interp::hold_site_program`]).
    pub(crate) site_held: FxHashMap<ObjRef, u32>,
}

impl PackageFields for PackageData {
    fn trace(&self, out: &mut Vec<ObjRef>) {
        let PackageData {
            program: _,
            hold: _,
            options: _,
            initial_options: _,
            security_manager,
            // Each `Routine` object here is in the package's `.ROUTINES`
            // table too, which `~addRoutine` writes.
            routines: _,
            routines_written: _,
            public_routines,
            merged_public_routines,
            classes,
            public_classes,
            merged_public_classes,
            namespaces,
            local,
            imports,
            parent,
            main_routine,
            tables,
            constants,
            site_held,
        } = self;
        out.extend(*security_manager);
        // The `Routine` objects `~addRoutine` filed as themselves, which the
        // table does not follow into these copies, and the package of each
        // `::ROUTINE`, as the merged `Routine` object holds it.
        for table in [public_routines, merged_public_routines] {
            out.extend(table.values().filter_map(|merged| match merged {
                MergedRoutine::Installed(_, object)
                | MergedRoutine::LibraryObject(_, object)
                | MergedRoutine::InternalObject(_, object) => Some(*object),
                _ => None,
            }));
        }
        // A package pins the classes it declares: a `::CLASS` class survives a
        // forced collection.
        out.extend(classes.values().copied());
        out.extend(public_classes.values().copied());
        out.extend(merged_public_classes.values().copied());
        out.extend(namespaces.values().copied());
        out.extend(*local);
        out.extend(imports.iter().copied());
        out.extend(*parent);
        out.extend(*main_routine);
        out.extend(tables.iter().flatten().copied());
        out.extend(constants.values().copied());
        out.extend(site_held.keys().copied());
    }

    fn clone_fields(&self) -> Box<SomePackageFields> {
        Box::new(self.clone())
    }
}

impl PackageData {
    /// Enters a class in this package. A private entry leaves the public
    /// table alone, even if that table already holds the same name.
    pub(crate) fn install_class(&mut self, name: Arc<[u8]>, class: ObjRef, public: bool) {
        if public {
            self.public_classes.insert(Arc::clone(&name), class);
        }
        self.classes.insert(name, class);
    }

    /// A fresh package's fields, over `program`.
    pub(crate) fn state(program: Option<ProgramId>) -> PackageState {
        PackageState::new(Box::new(PackageData {
            program,
            ..PackageData::default()
        }))
    }
}

impl Interp {
    /// The object standing for `program`'s package, or `None` before one has
    /// been built.
    #[inline]
    pub(crate) fn program_package(&self, program: ProgramId) -> Option<ObjRef> {
        self.programs.package(program)
    }

    /// `package`'s fields, or `None` for an object that is not a package.
    #[inline]
    pub(crate) fn package_data(&self, package: ObjRef) -> Option<&PackageData> {
        self.heap
            .get(package)?
            .body
            .package()?
            .downcast_ref::<PackageData>()
    }

    /// [`Interp::package_data`] for a caller that changes them. Every such
    /// write moves [`Interp::class_lookup_stamp`], because a package's class
    /// tables and parent are what a `.NAME` read's memo was answered from.
    #[inline]
    pub(crate) fn package_data_mut(&mut self, package: ObjRef) -> Option<&mut PackageData> {
        self.class_lookup_stamp += 1;
        self.heap
            .get_mut(package)?
            .body
            .package_mut()?
            .downcast_mut::<PackageData>()
    }

    /// The fields of `program`'s package, or `None` before it has been built.
    #[inline]
    pub(crate) fn program_data(&self, program: ProgramId) -> Option<&PackageData> {
        self.package_data(self.program_package(program)?)
    }

    /// The fields of `package`'s object, built first where it does not exist
    /// yet. May allocate, and so collect.
    pub(crate) fn package_fields_mut(
        &mut self,
        package: Package,
    ) -> Result<&mut PackageData, crate::error::Failure> {
        let object = self.package_object(package)?;
        Ok(self
            .package_data_mut(object)
            .expect("package_object builds a package body"))
    }

    /// The fields of `program`'s package, built first where it does not
    /// exist yet. May allocate, and so collect.
    pub(crate) fn program_fields_mut(
        &mut self,
        program: ProgramId,
    ) -> Result<&mut PackageData, crate::error::Failure> {
        self.package_fields_mut(Package::Program(program))
    }

    /// `package` and its fields, then each package up its parent chain.
    pub(crate) fn package_chain(
        &self,
        package: Option<ObjRef>,
    ) -> impl Iterator<Item = (ObjRef, &PackageData)> + '_ {
        let first = package.and_then(|package| Some((package, self.package_data(package)?)));
        // A parent is a package that existed before its child's program was
        // compiled, so the programs along a chain strictly decrease and the
        // chain cannot close; the bound costs less than that argument.
        std::iter::successors(first, |(_, data)| {
            let parent = data.parent?;
            Some((parent, self.package_data(parent)?))
        })
        .take(self.programs.len() + 1)
    }

    /// Whether `package` is the REXX package's own object, which
    /// refuses writes. A copy of it is not: the test is
    /// on the original object, and a copy is a new one.
    pub(crate) fn is_the_rexx_package(&self, package: ObjRef) -> bool {
        self.rexx_package == Some(package)
    }

    /// Which package a package object's code belongs to, or `None` for an
    /// object that is not a package.
    pub(crate) fn which_package(&self, package: ObjRef) -> Option<Package> {
        Some(match self.package_data(package)?.program {
            Some(program) => Package::Program(program),
            None => Package::Rexx,
        })
    }
}
