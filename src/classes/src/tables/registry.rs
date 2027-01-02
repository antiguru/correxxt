//! Class identities, names, native method metadata, and the registry's public
//! creation, removal and end-of-program operations.

use super::{ClassKind, ClassRegistry, OwnEntry};
use crate::ending::place_at_end;
use correxxt_core::{MethodId, ObjRef};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

const PREFIX: &[u8] = b"The ";
const SUFFIX: &[u8] = b" class";

impl ClassRegistry {
    /// Gives the class `id` the id string `name` and the default name made of it.
    fn name_class(&mut self, id: ObjRef, name: &[u8]) {
        self.default_names
            .insert(id, [PREFIX, name, SUFFIX].concat().into());
    }

    /// Enters the built-in class `name`, which `.NAME` finds.
    pub fn define_class(
        &mut self,
        id: ObjRef,
        name: &str,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) -> ObjRef {
        self.define_unregistered_class(id, name, superclass, kind, metaclass);
        self.by_name.insert(name.to_ascii_uppercase().into(), id);
        id
    }

    /// Enters the built-in class `name`, which `.NAME` doesn't find and
    /// [`Self::system_lookup`] does.
    pub fn define_system_class(
        &mut self,
        id: ObjRef,
        name: &str,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) -> ObjRef {
        self.define_unregistered_class(id, name, superclass, kind, metaclass);
        self.by_system_name
            .insert(name.to_ascii_uppercase().into(), id);
        id
    }

    /// Enters a class of a program, whose name its package knows.
    pub fn define_unregistered_class(
        &mut self,
        id: ObjRef,
        name: impl AsRef<[u8]>,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) -> ObjRef {
        self.add(id, superclass, kind, metaclass);
        self.name_class(id, name.as_ref());
        id
    }

    /// Enters the class `name` that the class method `new` of the metaclass
    /// `made_by` makes.
    pub fn define_plain_class(
        &mut self,
        id: ObjRef,
        name: impl AsRef<[u8]>,
        made_by: ObjRef,
        object: ObjRef,
    ) -> ObjRef {
        self.add_plain(id, made_by, object);
        self.name_class(id, name.as_ref());
        id
    }

    /// The built-in class that `.NAME` finds, in any case.
    pub fn lookup(&self, name: &str) -> Option<ObjRef> {
        self.by_name
            .get(name.to_ascii_uppercase().as_str())
            .copied()
    }

    /// [`Self::lookup`] for a name in upper case.
    pub fn lookup_upper(&self, upper: &[u8]) -> Option<ObjRef> {
        self.by_name.get(std::str::from_utf8(upper).ok()?).copied()
    }

    /// A class that [`Self::define_system_class`] entered.
    pub fn system_lookup(&self, name: &str) -> Option<ObjRef> {
        self.by_system_name
            .get(name.to_ascii_uppercase().as_str())
            .copied()
    }

    /// The id of the class, in the case it was declared in.
    pub fn id_string(&self, class: ObjRef) -> &[u8] {
        let default = self.default_name(class);
        &default[PREFIX.len()..default.len() - SUFFIX.len()]
    }

    /// The default name of a class object, which `SAY` shows: `The`, the id
    /// and `class`.
    pub fn default_name(&self, class: ObjRef) -> &[u8] {
        &self.default_names[&class]
    }

    /// The object name of a class object.
    pub fn object_name(&self, class: ObjRef) -> &[u8] {
        match self.object_names.get(&class) {
            Some(name) => name,
            None => self.default_name(class),
        }
    }

    /// The name `objectName=` last gave the class object, if any.
    pub fn set_name(&self, class: ObjRef) -> Option<&[u8]> {
        self.object_names.get(&class).map(Vec::as_slice)
    }

    /// `objectName=` for a class object.
    pub fn set_object_name(&mut self, class: ObjRef, name: impl AsRef<[u8]>) {
        let name = name.as_ref();
        self.object_names.insert(class, name.to_vec());
    }

    /// Every class [`Self::lookup`] finds, with its name in upper case.
    pub fn registered(&self) -> impl Iterator<Item = (&str, ObjRef)> {
        self.by_name.iter().map(|(name, id)| (name.as_ref(), *id))
    }

    /// Every class [`Self::system_lookup`] finds, with its name in upper case.
    pub fn system_registered(&self) -> impl Iterator<Item = (&str, ObjRef)> {
        self.by_system_name
            .iter()
            .map(|(name, id)| (name.as_ref(), *id))
    }

    /// Forgets the collected classes `dead`.
    pub fn expunge(&mut self, dead: &[ObjRef]) {
        self.remove(dead);
        for class in dead {
            self.default_names.remove(class);
            self.object_names.remove(class);
        }
        self.by_name.retain(|_, class| !dead.contains(class));
        self.by_system_name.retain(|_, class| !dead.contains(class));
    }

    /// Every class for which [`Self::owes_uninit`] holds, in the order in
    /// which the end of a program sends them the message
    /// ([`place_at_end`]), and records them all as done.
    pub fn take_owed_uninits(&mut self) -> Vec<ObjRef> {
        let mut owed = self.take_owed_by_turn();
        // This sort keeps the order of classes with the same place.
        owed.sort_by_key(|&class| place_at_end(self.id_string(class)));
        owed
    }

    /// Whether `class` is `other` or a class behind it.
    pub fn is_a(&self, class: ObjRef, other: ObjRef) -> bool {
        class == other
            || self
                .superclasses(class)
                .iter()
                .any(|&sup| self.is_a(sup, other))
    }

    /// The first superclass, which only `Object` lacks.
    pub fn superclass(&self, class: ObjRef) -> Option<ObjRef> {
        self.superclasses(class).first().copied()
    }

    /// What the instances of `class` find for `name`.
    pub fn lookup_instance_method(
        &self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
    ) -> Option<(ObjRef, MethodId)> {
        self.find(self.instance_view(class), name.as_ref())
    }

    /// What the class object `class` finds for `name`.
    pub fn lookup_class_method(
        &self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
    ) -> Option<(ObjRef, MethodId)> {
        self.find(self.class_view(class), name.as_ref())
    }

    /// Whether the instances of `class` find a method for `name`.
    pub fn has_method(&self, class: ObjRef, name: impl AsRef<[u8]>) -> bool {
        self.lookup_instance_method(class, name).is_some()
    }

    /// Whether the class object `class` finds a method for `name`.
    pub fn class_has_method(&self, class: ObjRef, name: impl AsRef<[u8]>) -> bool {
        self.lookup_class_method(class, name).is_some()
    }

    /// The names for which the instances of `class` find a method.
    pub fn instance_method_names(&self, class: ObjRef) -> BTreeSet<String> {
        self.method_names(self.instance_view(class))
    }

    /// The names for which the class object `class` finds a method.
    pub fn class_method_names(&self, class: ObjRef) -> BTreeSet<String> {
        self.method_names(self.class_view(class))
    }

    /// A method that no other has been given.
    pub fn mint_method_id(&mut self) -> MethodId {
        let id = MethodId(self.next_method);
        self.next_method += 1;
        id
    }

    /// Gives `class` a new instance method.
    pub fn add_instance_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) -> MethodId {
        let method = self.mint_method_id();
        self.define_instance_method(class, name, method);
        method
    }

    /// Gives `class` a new class method.
    pub fn add_class_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) -> MethodId {
        let method = self.mint_method_id();
        self.define_class_method(class, name.as_ref(), method);
        method
    }

    /// Gives `class` one instance method.
    pub fn define_instance_method(
        &mut self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
        method: MethodId,
    ) {
        self.define(class, &[(name.as_ref(), OwnEntry::Method(method))]);
    }

    /// Records a native method that only its own object may send.
    pub fn mark_private_native(&mut self, method: MethodId) {
        self.private_native_methods.push(method);
    }

    /// The methods [`Self::mark_private_native`] recorded.
    pub fn private_native_methods(&self) -> &[MethodId] {
        &self.private_native_methods
    }

    /// Records a native method that the security manager is asked about.
    pub fn mark_protected_native(&mut self, method: MethodId) {
        self.protected_native_methods.push(method);
    }

    /// The methods [`Self::mark_protected_native`] recorded.
    pub fn protected_native_methods(&self) -> &[MethodId] {
        &self.protected_native_methods
    }

    /// Records a native method that runs without its object's lock.
    pub fn mark_unguarded_native(&mut self, method: MethodId) {
        self.unguarded_native_methods.push(method);
    }

    /// The methods [`Self::mark_unguarded_native`] recorded.
    pub fn unguarded_native_methods(&self) -> &[MethodId] {
        &self.unguarded_native_methods
    }

    /// Records that the function of the built-in method `method` works on the
    /// instances of `class`, unless another class is recorded for it: classes
    /// that have a function in common have it from the first of them.
    pub fn set_native_receiver(&mut self, method: MethodId, class: ObjRef) {
        self.native_receivers.entry(method).or_insert(class);
    }

    /// The class [`Self::set_native_receiver`] recorded for `method`.
    pub fn native_receiver(&self, method: MethodId) -> Option<ObjRef> {
        self.native_receivers.get(&method).copied()
    }
}
