//! Which instance methods of the library's Rexx-written classes use their
//! object's state, and the check that refuses such a method where it runs in
//! a scope other than its class's own (r[class.object.deviation.206],
//! Deviation 206).
//!
//! The rule is read from the library program itself, one directive at a
//! time, the first time a method of that directive is entered: an instance
//! method uses its object's state where it is an `::ATTRIBUTE` that generates
//! its accessor, a method or attribute whose body has an `EXPOSE`, a `DELEGATE`
//! or generated accessor pair, or an `EXTERNAL` method bound to an entry point
//! that reads its receiver ([`Receiver::Read`]). Nothing else is checked: a
//! method that only sends messages, its own private ones included, reads no
//! variable of the wrong scope wherever it runs.

use correxxt_parse::{DirectiveKind, InstructionKind, Program};

use crate::dispatch::native::{self, Receiver};
use crate::error::Raised;
use crate::{Failure, Interp, ObjRef, ProgramId};

/// The verdict a directive has before it was classified.
const UNREAD: u16 = u16::MAX;
/// The verdict of a directive that is not checked.
const UNCHECKED: u16 = u16::MAX - 1;

/// One `::CLASS` directive of the library program.
#[derive(Clone)]
pub(crate) struct LibraryClass {
    /// The index of the `::CLASS` directive.
    pub(crate) directive: usize,
    /// The file of the library the directive lies in.
    pub(crate) file: Option<&'static str>,
    /// The class's name in upper case, as its package holds it.
    /// Copies share the spelling and resolve the object independently.
    pub(crate) name: std::sync::Arc<[u8]>,
    /// The class object, once a check has looked it up. The library package
    /// holds it for the interpreter's life.
    object: Option<ObjRef>,
    /// The classes `share_library_methods` copied this class's instance
    /// methods into, where they run in that class's scope.
    copies: Vec<ObjRef>,
}

/// The checked methods of the library program.
#[derive(Clone)]
pub(crate) struct LibraryChecks {
    /// The library program.
    pub(crate) program: ProgramId,
    /// The library's package, which holds its classes.
    package: ObjRef,
    /// Its `::CLASS` directives, in program order.
    pub(crate) classes: Vec<LibraryClass>,
    /// Per directive of the program: [`UNREAD`], [`UNCHECKED`], or the index
    /// in `classes` of the class whose state the method uses.
    verdicts: Vec<u16>,
}

impl LibraryChecks {
    /// The table for `program`, the library program, whose package is
    /// `package`, with no directive classified yet.
    pub(crate) fn new(program_id: ProgramId, program: &Program, package: ObjRef) -> Self {
        let classes = program
            .directives
            .iter()
            .enumerate()
            .filter_map(|(index, directive)| match &directive.kind {
                DirectiveKind::Class(class) => Some(LibraryClass {
                    directive: index,
                    file: correxxt_lib::file_at(directive.clause_span.start),
                    name: class.name.to_ascii_uppercase().into(),
                    object: None,
                    copies: Vec::new(),
                }),
                _ => None,
            })
            .collect();
        LibraryChecks {
            program: program_id,
            package,
            classes,
            verdicts: vec![UNREAD; program.directives.len()],
        }
    }
}

/// The index in `classes` of the class that owns directive `index`: the last
/// `::CLASS` before it, where that lies in the same file of the library.
/// A directive a file starts with before its first `::CLASS`, a floating
/// `::METHOD` included, belongs to no class.
fn owning_class(classes: &[LibraryClass], program: &Program, index: usize) -> Option<usize> {
    let at = classes.partition_point(|class| class.directive < index);
    let slot = at.checked_sub(1)?;
    let file = correxxt_lib::file_at(program.directives.get(index)?.clause_span.start);
    (file.is_some() && classes[slot].file == file).then_some(slot)
}

/// Whether `body` exposes any of its object's variables.
fn exposes(body: Option<&correxxt_parse::CodeBody>) -> bool {
    body.is_some_and(|body| {
        body.instructions
            .iter()
            .any(|instruction| matches!(instruction.kind, InstructionKind::Expose { .. }))
    })
}

/// Whether the instance method directive `index` of `program` uses its
/// object's state. A class method, an `ABSTRACT` one and any other directive
/// uses none that this rule covers.
pub(crate) fn uses_object_state(program: &Program, index: usize) -> bool {
    let Some(directive) = program.directives.get(index) else {
        return false;
    };
    match &directive.kind {
        DirectiveKind::Method(method) => {
            if method.class_method || method.abstract_ {
                return false;
            }
            if method.attribute || method.delegate.is_some() {
                return true;
            }
            if method.external.is_some() {
                return match native::method_external(method) {
                    Some(native::MethodExternal::LibraryRexx(Ok(entry))) => {
                        entry.receiver == Receiver::Read
                    }
                    // An entry the package does not export, or an
                    // `ATTRIBUTE` pair, is taken to read its receiver.
                    _ => true,
                };
            }
            exposes(method.body.as_deref())
        }
        DirectiveKind::Attribute(attribute) => {
            if attribute.class_method || attribute.abstract_ {
                return false;
            }
            if attribute.external.is_some() || attribute.delegate.is_some() {
                return true;
            }
            match attribute.body.as_deref() {
                // A generated getter or setter reads or writes the variable
                // of its name.
                None => true,
                body => exposes(body),
            }
        }
        _ => false,
    }
}

impl Interp {
    /// Where an instance method of a Rexx-written library class that uses its
    /// object's state, entered in scope `scope` on `receiver`, runs
    /// (r[class.object.library-scope], r[class.object.deviation.206]):
    /// `Ok(None)` in `scope`, as resolved; `Ok(Some(class))` in the scope of
    /// `class`, the method's own, where it was borrowed by `define`,
    /// `setMethod`, `enhanced` or `run` onto an object whose classes include
    /// `class`, which then holds the object's state in that scope; and
    /// `SYNTAX 98.907` on any other object, whose scopes hold none of the
    /// variables the method uses. The check sends the receiver nothing, and
    /// the error is the sender's: no activation of the method has begun.
    ///
    /// A send whose scope is the class's own runs as resolved: it reaches
    /// only an object whose classes include the class, since a scope outside
    /// them is refused before any method runs (`SYNTAX 93.957`, for a message
    /// to the superclass, `FORWARD CLASS` and a `Message` with a scope alike),
    /// and the same predicate decides that refusal and this switch.
    #[inline]
    pub(crate) fn check_library_scope(
        &mut self,
        program: ProgramId,
        directive: usize,
        scope: ObjRef,
        receiver: ObjRef,
    ) -> Result<Option<ObjRef>, Failure> {
        match &self.library_checks {
            Some(checks) if checks.program == program => {
                self.check_library_scope_slow(directive, scope, receiver)
            }
            _ => Ok(None),
        }
    }

    /// [`Interp::check_library_scope`] for a directive of the library
    /// program.
    #[inline(never)]
    fn check_library_scope_slow(
        &mut self,
        directive: usize,
        scope: ObjRef,
        receiver: ObjRef,
    ) -> Result<Option<ObjRef>, Failure> {
        let Some(slot) = self.library_verdict(directive) else {
            return Ok(None);
        };
        let Some(class) = self.library_class_object(slot) else {
            return Ok(None);
        };
        if class == scope {
            return Ok(None);
        }
        let copied = self
            .library_checks
            .as_ref()
            .and_then(|checks| checks.classes.get(slot))
            .is_some_and(|checked| checked.copies.contains(&scope));
        if copied {
            return Ok(None);
        }
        if self.is_instance_of_scope(receiver, class) {
            return Ok(Some(class));
        }
        let kind = self.scope_id(class);
        Err(Raised::receiver_kind(&kind).into())
    }

    /// Whether `receiver` is an instance of `class` or of a subclass, as a
    /// borrowed library method of `class` asks before it runs in that class's
    /// scope. An ordinary object is asked whether its behaviour folds in the
    /// scope, as a scope override asks (`SYNTAX 93.957`). A class object is
    /// asked as `isInstanceOf` asks, by its metaclass: its class-side
    /// behaviour also folds in the scope of each superclass whose class
    /// methods it inherits, which makes the class object of a subclass of
    /// `class` no instance of it, while a class whose metaclass is `class` is
    /// one.
    fn is_instance_of_scope(&mut self, receiver: ObjRef, class: ObjRef) -> bool {
        if !self.is_class_object(receiver) {
            return self.receiver_has_scope(receiver, class);
        }
        self.class_of_value(receiver)
            .is_some_and(|metaclass| self.classes().is_a(metaclass, class))
    }

    /// The class whose state library directive `directive` uses, as an index
    /// of [`LibraryChecks::classes`], or `None` where the directive is not
    /// checked. Classified on the first ask.
    pub(crate) fn library_verdict(&mut self, directive: usize) -> Option<usize> {
        let checks = self.library_checks.as_ref()?;
        let verdict = *checks.verdicts.get(directive)?;
        if verdict != UNREAD {
            return (verdict != UNCHECKED).then_some(usize::from(verdict));
        }
        let program = std::rc::Rc::clone(self.programs.get(checks.program)?);
        let owner = owning_class(&checks.classes, &program, directive)
            .filter(|_| uses_object_state(&program, directive));
        let verdict = owner
            .and_then(|slot| u16::try_from(slot).ok())
            .filter(|slot| *slot < UNCHECKED)
            .unwrap_or(UNCHECKED);
        if let Some(checks) = self.library_checks.as_mut()
            && let Some(stored) = checks.verdicts.get_mut(directive)
        {
            *stored = verdict;
        }
        (verdict != UNCHECKED).then_some(usize::from(verdict))
    }

    /// The class object of library class `slot`, looked up in the library
    /// package once.
    fn library_class_object(&mut self, slot: usize) -> Option<ObjRef> {
        let checks = self.library_checks.as_ref()?;
        let class = checks.classes.get(slot)?;
        if let Some(object) = class.object {
            return Some(object);
        }
        let found = *self
            .package_data(checks.package)?
            .classes
            .get(&*class.name)?;
        if let Some(class) = self
            .library_checks
            .as_mut()
            .and_then(|checks| checks.classes.get_mut(slot))
        {
            class.object = Some(found);
        }
        Some(found)
    }

    /// Gives four built-in classes the instance methods of a class of the library as methods of
    /// their own: `Set` those of `SetMixin`, `Bag` those of `BagMixin`, `Relation` those of
    /// `ManyItemMixin` and `Supplier` those of `SupplierMixin`.
    ///
    /// # Panics
    ///
    /// Where one of the eight classes isn't there.
    pub(crate) fn share_library_methods(&mut self) {
        for (target, source) in [
            ("Set", "SETMIXIN"),
            ("Bag", "BAGMIXIN"),
            ("Relation", "MANYITEMMIXIN"),
            ("Supplier", "SUPPLIERMIXIN"),
        ] {
            let library = self
                .library_checks
                .iter()
                .flat_map(|checks| &checks.classes);
            let source = library
                .map(|class| &*class.name)
                .position(|name| name == source.as_bytes())
                .and_then(|slot| self.library_class_object(slot))
                .unwrap_or_else(|| panic!("the library has no class {source}"));
            let target = self
                .classes()
                .lookup(target)
                .unwrap_or_else(|| panic!("no built-in class {target}"));
            self.classes().copy_methods(target, source);
            self.note_library_copy(source, target);
        }
    }

    /// Records that `share_library_methods` copied the instance methods of
    /// `source` into `target`, where they run in `target`'s scope: that scope
    /// is then the copied methods' own as well.
    pub(crate) fn note_library_copy(&mut self, source: ObjRef, target: ObjRef) {
        let count = self
            .library_checks
            .as_ref()
            .map_or(0, |checks| checks.classes.len());
        for slot in 0..count {
            if self.library_class_object(slot) == Some(source)
                && let Some(class) = self
                    .library_checks
                    .as_mut()
                    .and_then(|checks| checks.classes.get_mut(slot))
                && !class.copies.contains(&target)
            {
                class.copies.push(target);
            }
        }
    }
}

#[cfg(test)]
mod tests;
