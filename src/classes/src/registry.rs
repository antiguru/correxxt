//! `ClassRegistry`: class objects, and the name-to-class registry, over
//! [`ClassGraph`].

use crate::class_graph::{ClassGraph, ClassKind, Epoch, InheritRefusal};
use crate::method_dict::MethodSlot;
use correxxt_core::MethodId;
use correxxt_core::NameMap;
use correxxt_core::{BehaviourHandle, ObjRef};

/// Every map here is a [`NameMap`], for the reason
/// [`crate::MethodDict`] states: they are all written once per class while
/// the library is being built, before a program's first clause runs.
pub struct ClassRegistry {
    graph: ClassGraph,
    next_method: u32,
    /// Id string as declared (`~id`), keyed by identity.
    names: NameMap<ObjRef, Vec<u8>>,
    /// `~defaultName`, keyed by identity -- see [`ClassRegistry::default_name`].
    default_names: NameMap<ObjRef, Vec<u8>>,
    /// `~objectName=`'s store for a class object, keyed by identity, holding
    /// only the classes something has renamed.
    object_names: NameMap<ObjRef, Vec<u8>>,
    /// Uppercased name -> identity, the registry's own lookup direction -- each
    /// class is put into `.environment` under its uppercased name.
    by_name: NameMap<String, ObjRef>,
    /// The same direction for the kernel directory, a second table `.NAME`
    /// never reaches. See [`ClassRegistry::define_system_class`].
    by_system_name: NameMap<String, ObjRef>,
    /// The bootstrap's private-method rows, in mint order -- see
    /// [`ClassRegistry::private_native_methods`].
    private_native_methods: Vec<MethodId>,
    /// The bootstrap's protected instance- and class-method rows, in mint order
    /// -- see [`ClassRegistry::protected_native_methods`].
    protected_native_methods: Vec<MethodId>,
    /// The native methods the bootstrap marks unguarded, in mint order
    /// -- see [`ClassRegistry::unguarded_native_methods`].
    unguarded_native_methods: Vec<MethodId>,
}

impl Default for ClassRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ClassRegistry {
    pub fn new() -> Self {
        Self {
            graph: ClassGraph::new(),
            next_method: 0,
            names: NameMap::default(),
            default_names: NameMap::default(),
            object_names: NameMap::default(),
            by_name: NameMap::default(),
            by_system_name: NameMap::default(),
            private_native_methods: Vec::new(),
            protected_native_methods: Vec::new(),
            unguarded_native_methods: Vec::new(),
        }
    }

    fn next_method_id(&mut self) -> MethodId {
        let id = MethodId(self.next_method);
        self.next_method += 1;
        id
    }

    /// Gives the class `id` the id string `name` and the default name made of it.
    fn name_class(&mut self, id: ObjRef, name: &[u8]) {
        self.names.insert(id, name.to_vec());
        self.default_names
            .insert(id, [b"The ".as_slice(), name, b" class"].concat());
    }

    /// Register `id` (already allocated by the caller) as a class
    /// named `name`, and build its graph entry -- `~subclass`/bootstrap
    /// construction plus the environment registration, fused into one call
    /// since this crate models no separate install step.
    pub fn define_reserved(
        &mut self,
        id: ObjRef,
        name: &str,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) {
        self.graph.define_class(id, superclass, kind, metaclass);
        self.name_class(id, name.as_bytes());
        self.by_name.insert(name.to_ascii_uppercase(), id);
    }

    /// Allocate a fresh identity and register it in one step -- the
    /// ordinary case, every class except the `.Object`/`.Class` bootstrap
    /// pair (which must reserve both ids before either is defined).
    pub fn define_class(
        &mut self,
        id: ObjRef,
        name: &str,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) -> ObjRef {
        self.define_reserved(id, name, superclass, kind, metaclass);
        id
    }

    /// Allocate a fresh identity and give it an id string, **without**
    /// registering the name -- what a `::CLASS` directive creates.
    pub fn define_unregistered_class(
        &mut self,
        id: ObjRef,
        name: impl AsRef<[u8]>,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) -> ObjRef {
        let name = name.as_ref();
        self.graph.define_class(id, superclass, kind, metaclass);
        self.name_class(id, name);
        id
    }

    /// [`ClassGraph::define_cloned_class`], with the id string `name`.
    pub fn define_cloned_class(
        &mut self,
        id: ObjRef,
        name: impl AsRef<[u8]>,
        receiver: ObjRef,
        root: ObjRef,
        metaclass: ObjRef,
    ) -> ObjRef {
        let name = name.as_ref();
        self.graph
            .define_cloned_class(id, receiver, root, metaclass);
        self.name_class(id, name);
        id
    }

    /// See [`ClassGraph::hiding_behaviour`].
    pub fn hiding_behaviour(&mut self, class: ObjRef, hidden: &[&str]) -> BehaviourHandle {
        self.graph.hiding_behaviour(class, hidden)
    }

    /// See [`ClassGraph::behaviour_names`].
    pub fn behaviour_names(&self, class: ObjRef) -> usize {
        self.graph.behaviour_names(class)
    }

    /// See [`ClassGraph::own_method_names`].
    pub fn own_method_names(&self, class: ObjRef) -> usize {
        self.graph.own_method_names(class)
    }

    /// See [`ClassGraph::is_cloned`].
    pub fn is_cloned(&self, class: ObjRef) -> bool {
        self.graph.is_cloned(class)
    }

    /// See [`ClassGraph::reparent`].
    pub fn reparent(&mut self, id: ObjRef, superclass: ObjRef, kind: ClassKind, metaclass: ObjRef) {
        self.graph.reparent(id, superclass, kind, metaclass);
    }

    /// See [`ClassGraph::complete_mixin`].
    pub fn complete_mixin(&mut self, id: ObjRef) {
        self.graph.complete_mixin(id);
    }

    /// See [`ClassGraph::unlist_subclass`].
    pub fn unlist_subclass(&mut self, id: ObjRef) {
        self.graph.unlist_subclass(id);
    }

    /// See [`ClassGraph::enhance_instance_methods`].
    pub fn enhance_instance_methods<N: AsRef<[u8]>>(
        &mut self,
        class: ObjRef,
        scope: ObjRef,
        methods: &[(N, Option<MethodId>)],
    ) {
        self.graph.enhance_instance_methods(class, scope, methods);
    }

    /// See [`ClassGraph::set_owning_class`].
    pub fn set_owning_class(&mut self, class: ObjRef, owner: ObjRef) {
        self.graph.set_owning_class(class, owner);
    }

    /// Allocate a fresh identity and give it an id string, registered in the
    /// **kernel** directory rather than the environment one, which is what a
    /// special (system) class definition does.
    pub fn define_system_class(
        &mut self,
        id: ObjRef,
        name: &str,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) -> ObjRef {
        self.graph.define_class(id, superclass, kind, metaclass);
        self.name_class(id, name.as_bytes());
        self.by_system_name.insert(name.to_ascii_uppercase(), id);
        id
    }

    /// `.NAME` resolution's terminal step: an uppercased lookup against this
    /// flat table. `None` for anything not in this registry -- deferred
    /// classes included, since deferring one is exactly declining to add it
    /// here, and a system class, which is registered in the other table.
    pub fn lookup(&self, name: &str) -> Option<ObjRef> {
        self.by_name.get(&name.to_ascii_uppercase()).copied()
    }

    /// [`Self::lookup`] for a caller that already holds the uppercased name as
    /// bytes, which every `.NAME` resolution does.
    pub fn lookup_upper(&self, upper: &[u8]) -> Option<ObjRef> {
        self.by_name.get(std::str::from_utf8(upper).ok()?).copied()
    }

    /// The kernel directory's own lookup: what [`Self::define_system_class`]
    /// registered, and nothing [`Self::lookup`] answers.
    pub fn system_lookup(&self, name: &str) -> Option<ObjRef> {
        self.by_system_name.get(&name.to_ascii_uppercase()).copied()
    }

    /// `~id` -- the string a class was declared with, unmodified case.
    pub fn id_string(&self, class: ObjRef) -> &[u8] {
        &self.names[&class]
    }

    /// `~defaultName`,
    /// which is the id with `The ` in front and ` class` behind it, and is
    /// what `SAY` prints for a class object.
    pub fn default_name(&self, class: ObjRef) -> &[u8] {
        &self.default_names[&class]
    }

    /// `~objectName` for a class object: what `~objectName=` last stored, or
    /// [`Self::default_name`] for a class nothing has renamed.
    pub fn object_name(&self, class: ObjRef) -> &[u8] {
        match self.object_names.get(&class) {
            Some(name) => name,
            None => self.default_name(class),
        }
    }

    /// The name `~objectName=` last stored for a class object, if any.
    pub fn set_name(&self, class: ObjRef) -> Option<&[u8]> {
        self.object_names.get(&class).map(Vec::as_slice)
    }

    /// `~objectName=` for a class object.
    pub fn set_object_name(&mut self, class: ObjRef, name: impl AsRef<[u8]>) {
        let name = name.as_ref();
        self.object_names.insert(class, name.to_vec());
    }

    /// Every class this registry answers [`Self::lookup`] for, as
    /// (uppercased name, identity).
    pub fn registered(&self) -> impl Iterator<Item = (&str, ObjRef)> {
        self.by_name.iter().map(|(name, id)| (name.as_str(), *id))
    }

    /// Every class this registry answers [`Self::system_lookup`] for, as
    /// (uppercased name, identity).
    pub fn system_registered(&self) -> impl Iterator<Item = (&str, ObjRef)> {
        self.by_system_name
            .iter()
            .map(|(name, id)| (name.as_str(), *id))
    }

    /// `~class`, for a class object: the class its own behaviour belongs to
    /// -- [`ClassGraph::owning_class`], **not**
    /// [`ClassGraph::metaclass`].
    pub fn class_of(&self, class: ObjRef) -> ObjRef {
        self.graph.owning_class(class)
    }

    /// See [`ClassGraph::class_references`].
    pub fn class_references(&self, class: ObjRef, out: &mut Vec<ObjRef>) {
        self.graph.class_references(class, out);
    }

    /// `~metaClass`.
    pub fn metaclass(&self, class: ObjRef) -> ObjRef {
        self.graph.metaclass(class)
    }

    /// `~isMetaClass` -- see [`ClassGraph::is_metaclass`].
    pub fn is_metaclass(&self, class: ObjRef) -> bool {
        self.graph.is_metaclass(class)
    }

    /// `~queryMixinClass` -- see [`ClassGraph::is_mixin`].
    pub fn is_mixin(&self, class: ObjRef) -> bool {
        self.graph.is_mixin(class)
    }

    /// See [`ClassGraph::bootstrap_metaclass`].
    pub fn bootstrap_metaclass(&mut self, class: ObjRef) {
        self.graph.bootstrap_metaclass(class);
    }

    /// `~baseClass` -- see [`ClassGraph::base_class`].
    pub fn base_class(&self, class: ObjRef) -> ObjRef {
        self.graph.base_class(class)
    }

    /// Whether `class`'s instances need `UNINIT` -- see
    /// [`ClassGraph::has_uninit`].
    pub fn has_uninit(&self, class: ObjRef) -> bool {
        self.graph.has_uninit(class)
    }

    /// See [`ClassGraph::check_uninit`].
    pub fn check_uninit(&mut self, class: ObjRef) {
        self.graph.check_uninit(class);
    }

    /// See [`ClassGraph::has_dropped_methods`].
    pub fn has_dropped_methods(&self) -> bool {
        self.graph.has_dropped_methods()
    }

    /// See [`ClassGraph::forget_dropped_methods`].
    pub fn forget_dropped_methods(&mut self) {
        self.graph.forget_dropped_methods();
    }

    /// See [`ClassGraph::take_unnamed_methods`].
    pub fn take_unnamed_methods(&mut self) -> Vec<(ObjRef, MethodId)> {
        self.graph.take_unnamed_methods()
    }

    /// See [`ClassGraph::drop_later`].
    pub fn drop_later(&mut self, class: ObjRef, method: MethodId) {
        self.graph.drop_later(class, method);
    }

    /// Drops every row keyed by a class the collector took.
    pub fn expunge(&mut self, dead: &[ObjRef]) {
        let ClassRegistry {
            graph,
            next_method: _,
            names,
            default_names,
            object_names,
            by_name,
            by_system_name,
            private_native_methods: _,
            protected_native_methods: _,
            unguarded_native_methods: _,
        } = self;
        graph.expunge(dead);
        for class in dead {
            names.remove(class);
            default_names.remove(class);
            object_names.remove(class);
        }
        by_name.retain(|_, class| !dead.contains(class));
        by_system_name.retain(|_, class| !dead.contains(class));
    }

    /// See [`ClassGraph::has_pending_class_uninit`].
    pub fn has_pending_class_uninit(&self, class: ObjRef) -> bool {
        self.graph.has_pending_class_uninit(class)
    }

    /// See [`ClassGraph::forget_uninit_class`].
    pub fn forget_uninit_class(&mut self, class: ObjRef) {
        self.graph.forget_uninit_class(class);
    }

    /// The class objects with a class-side `UNINIT`, in the order the
    /// termination sweep runs them, **taken out of the registry**.
    pub fn take_uninit_classes_in_sweep_order(&mut self) -> Vec<ObjRef> {
        let mut sweep = self.graph.take_uninit_classes();
        sweep.sort_by_key(|&class| uninit_bucket(self.id_string(class)));
        sweep
    }

    /// See [`ClassGraph::refresh_parent_has_uninit`].
    pub fn refresh_parent_has_uninit(&mut self, class: ObjRef) {
        self.graph.refresh_parent_has_uninit(class);
    }

    /// Whether a class `class` inherits from defines `UNINIT` -- see
    /// [`ClassGraph::parent_has_uninit`].
    pub fn parent_has_uninit(&self, class: ObjRef) -> bool {
        self.graph.parent_has_uninit(class)
    }

    /// See [`ClassGraph::make_abstract`].
    pub fn make_abstract(&mut self, class: ObjRef) {
        self.graph.make_abstract(class);
    }

    /// See [`ClassGraph::is_abstract`].
    pub fn is_abstract(&self, class: ObjRef) -> bool {
        self.graph.is_abstract(class)
    }

    /// `~superClass` -- the first entry of `~superClasses`, or `None` for
    /// `.Object`.
    pub fn superclass(&self, class: ObjRef) -> Option<ObjRef> {
        self.graph.ancestors(class).first().copied()
    }

    /// `~superClasses`.
    pub fn superclasses(&self, class: ObjRef) -> &[ObjRef] {
        self.graph.ancestors(class)
    }

    /// `~subClasses`, the reverse edge every `define_class`/`inherit` call
    /// maintains alongside `superclasses`.
    pub fn subclasses(&self, class: ObjRef) -> &[ObjRef] {
        self.graph.subclasses(class)
    }

    /// The stamp an answer derived from the superclass lists or from the
    /// registered names is valid against -- see [`ClassGraph::ancestry_stamp`].
    /// Every change to [`Self::lookup`]'s table also moves it, since a name is
    /// only registered by a define and only dropped by an expunge.
    pub fn ancestry_stamp(&self) -> u64 {
        self.graph.ancestry_stamp()
    }

    /// `~isA`/`~isSubclassOf` -- the same test as `~isA`: `class == other`, or
    /// any of `class`'s ancestors is compatible with `other`, recursively over
    /// the same `superClasses` list `~superClasses` reads (not the flattened
    /// behaviour -- a mixin donated only through `inheritInstanceMethods` does
    /// **not** make `~isA` true).
    pub fn is_a(&self, class: ObjRef, other: ObjRef) -> bool {
        class == other
            || self
                .graph
                .ancestors(class)
                .iter()
                .any(|&sup| self.is_a(sup, other))
    }

    /// The class's own instance method set -- the sixth probe, not
    /// optional. Delegates to [`ClassGraph::method_names_at`] against the
    /// class's *current* instance behaviour.
    pub fn instance_method_names(&self, class: ObjRef) -> std::collections::BTreeSet<String> {
        self.graph
            .method_names_at(self.graph.instance_behaviour_handle(class))
    }

    /// `class`'s own, unflattened instance-method names (no ancestor
    /// donations) -- see [`ClassGraph::own_instance_method_names`].
    pub fn own_instance_method_names(&self, class: ObjRef) -> std::collections::BTreeSet<String> {
        self.graph.own_instance_method_names(class)
    }

    /// `~method`'s own lookup: whether `name` is in `class`'s own, unflattened
    /// instance-method dictionary, which retrieves from that dictionary
    /// directly and so answers nothing for an inherited, donated or class-side
    /// name. See [`ClassGraph::has_own_instance_method`].
    pub fn has_own_instance_method(&self, class: ObjRef, name: impl AsRef<[u8]>) -> bool {
        self.graph.has_own_instance_method(class, name)
    }

    /// See [`ClassGraph::repoint_instance_method`].
    pub fn repoint_instance_method(
        &mut self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
        old: MethodId,
        new: MethodId,
    ) {
        self.graph.repoint_instance_method(class, name, old, new);
    }

    /// See [`ClassGraph::held_elsewhere`].
    pub fn held_elsewhere(&self, method: MethodId, class: ObjRef) -> bool {
        self.graph.held_elsewhere(method, class)
    }

    /// What `~method` actually reads -- see [`ClassGraph::own_instance_slot`].
    pub fn own_instance_slot(&self, class: ObjRef, name: impl AsRef<[u8]>) -> Option<MethodSlot> {
        self.graph.own_instance_slot(class, name)
    }

    /// `class`'s own, unflattened class-method names -- see
    /// [`ClassGraph::own_class_method_names`].
    pub fn own_class_method_names(&self, class: ObjRef) -> std::collections::BTreeSet<String> {
        self.graph.own_class_method_names(class)
    }

    /// The class object's own (class-side) method set -- what `.class`'s
    /// class-behaviour merge donates on top of each class's own
    /// `::method ... class` definitions.
    pub fn class_method_names(&self, class: ObjRef) -> std::collections::BTreeSet<String> {
        self.graph
            .method_names_at(self.graph.class_behaviour_handle(class))
    }

    /// True once `scope` is folded into `class`'s current class-behaviour --
    /// see [`ClassGraph::has_scope_at`] for why this, not a method-presence
    /// check, is what witnesses [`MethodDict::merge`](crate::MethodDict::merge)'s
    /// scope-copying half of the metaclass merge.
    pub fn class_behaviour_has_scope(&self, class: ObjRef, scope: ObjRef) -> bool {
        self.graph
            .has_scope_at(self.graph.class_behaviour_handle(class), scope)
    }

    /// An ordinary (unscoped) message resolution against `class`'s current
    /// instance behaviour: the scope the winning entry came from, and the
    /// method it names, which every message send calls.
    pub fn lookup_instance_method(
        &self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
    ) -> Option<(ObjRef, MethodId)> {
        self.graph
            .lookup_at(self.graph.instance_behaviour_handle(class), name)
    }

    /// The handle a class hands to an instance built now -- what
    /// [`correxxt_core::Body::Instance`] stores, and what every reader below
    /// takes in place of a class.
    pub fn instance_behaviour_handle(&self, class: ObjRef) -> BehaviourHandle {
        self.graph.instance_behaviour_handle(class)
    }

    /// An ordinary (unscoped) resolution against a behaviour a receiver holds,
    /// which every message send calls on `behaviour` and not on the class.
    pub fn lookup_at(
        &self,
        handle: BehaviourHandle,
        name: impl AsRef<[u8]>,
    ) -> Option<(ObjRef, MethodId)> {
        self.graph.lookup_at(handle, name)
    }

    /// A scope-override resolution against a behaviour a receiver holds, which
    /// a scope-override message send calls. See
    /// [`MethodDict::lookup_from_scope`](crate::MethodDict::lookup_from_scope)
    /// for what `start_scope` selects.
    pub fn lookup_from_scope_at(
        &self,
        handle: BehaviourHandle,
        name: impl AsRef<[u8]>,
        start_scope: ObjRef,
    ) -> Option<(ObjRef, MethodId)> {
        self.graph.lookup_from_scope_at(handle, name, start_scope)
    }

    /// `~hasMethod` against a behaviour a receiver holds.
    pub fn has_method_at(&self, handle: BehaviourHandle, name: impl AsRef<[u8]>) -> bool {
        self.graph.has_method_at(handle, name)
    }

    /// Every name a behaviour a receiver holds resolves -- what
    /// `Object~instanceMethods` walks, the counterpart of
    /// [`ClassRegistry::instance_method_names`] for a receiver that carries a
    /// handle rather than a class.
    pub fn method_names_at(&self, handle: BehaviourHandle) -> std::collections::BTreeSet<String> {
        self.graph.method_names_at(handle)
    }

    /// See [`ClassGraph::defined_entries_at`].
    pub fn defined_entries_at(&self, handle: BehaviourHandle) -> Vec<(Vec<u8>, ObjRef, MethodId)> {
        self.graph.defined_entries_at(handle)
    }

    /// [`Self::defined_entries_at`] for `class`'s class-side behaviour.
    pub fn class_defined_entries(&self, class: ObjRef) -> Vec<(Vec<u8>, ObjRef, MethodId)> {
        self.graph
            .defined_entries_at(self.graph.class_behaviour_handle(class))
    }

    /// True once `scope` is folded into a behaviour a receiver holds -- what
    /// the scope-override validation asks before a `target~name:scope` send may
    /// start its lookup at `scope`.
    pub fn behaviour_has_scope(&self, handle: BehaviourHandle, scope: ObjRef) -> bool {
        self.graph.has_scope_at(handle, scope)
    }

    /// The scopes folded into a behaviour a receiver holds, each after the
    /// scopes it sees past itself.
    pub fn scopes_at(&self, handle: BehaviourHandle) -> &[ObjRef] {
        self.graph.scopes_at(handle)
    }

    /// [`Self::scopes_at`] for `class`'s class-side behaviour.
    pub fn class_scopes(&self, class: ObjRef) -> &[ObjRef] {
        self.graph
            .scopes_at(self.graph.class_behaviour_handle(class))
    }

    /// The scope a `SUPER` reference resolves to for a method found at `scope` in a
    /// behaviour a receiver holds.
    pub fn super_scope_at(&self, handle: BehaviourHandle, scope: ObjRef) -> Option<ObjRef> {
        self.graph.resolve_super_scope_at(handle, scope)
    }

    /// The graph's dispatch stamp: see [`ClassGraph::epoch`].
    pub fn epoch(&self) -> Epoch {
        self.graph.epoch()
    }

    /// An ordinary message resolution against the class object itself --
    /// `class`'s current class behaviour, which is what a send to the class
    /// rather than to one of its instances answers from.
    pub fn lookup_class_method(
        &self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
    ) -> Option<(ObjRef, MethodId)> {
        self.graph
            .lookup_at(self.graph.class_behaviour_handle(class), name)
    }

    /// A scope-override message resolution against the class object itself --
    /// the class-behaviour twin of [`Self::lookup_from_scope_at`].
    pub fn lookup_class_method_from_scope(
        &self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
        start_scope: ObjRef,
    ) -> Option<(ObjRef, MethodId)> {
        self.graph
            .lookup_from_scope_at(self.graph.class_behaviour_handle(class), name, start_scope)
    }

    /// The same for a method found in `class`'s class behaviour, which is
    /// what a class method's own `SUPER` reads.
    pub fn class_super_scope(&self, class: ObjRef, scope: ObjRef) -> Option<ObjRef> {
        self.graph
            .resolve_super_scope_at(self.graph.class_behaviour_handle(class), scope)
    }

    /// `~hasMethod` against the class's current instance behaviour.
    pub fn has_method(&self, class: ObjRef, name: impl AsRef<[u8]>) -> bool {
        self.graph.has_method(class, name)
    }

    /// `~hasMethod` sent to the class object itself.
    pub fn class_has_method(&self, class: ObjRef, name: impl AsRef<[u8]>) -> bool {
        self.graph.class_has_method(class, name)
    }

    /// [`ClassGraph::define`] of an instance method with a freshly minted [`MethodId`]. A
    /// caller installing several at once mints them with [`Self::mint_method_id`] and
    /// defines them with [`Self::define_instance_methods_in_turn`].
    pub fn add_instance_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) -> MethodId {
        let method = self.next_method_id();
        self.graph.define(class, name, method);
        method
    }

    /// Records `method` as one of the bootstrap's private-method rows.
    pub fn mark_private_native(&mut self, method: MethodId) {
        self.private_native_methods.push(method);
    }

    /// The native methods the bootstrap marks private, in mint order.
    pub fn private_native_methods(&self) -> &[MethodId] {
        &self.private_native_methods
    }

    /// Records `method` as one of the bootstrap's protected-method rows.
    pub fn mark_protected_native(&mut self, method: MethodId) {
        self.protected_native_methods.push(method);
    }

    /// The native methods the bootstrap marks protected, in mint order.
    pub fn protected_native_methods(&self) -> &[MethodId] {
        &self.protected_native_methods
    }

    /// Records `method` as one of the bootstrap's unguarded-method rows.
    pub fn mark_unguarded_native(&mut self, method: MethodId) {
        self.unguarded_native_methods.push(method);
    }

    /// The native methods the bootstrap marks unguarded, in mint order.
    pub fn unguarded_native_methods(&self) -> &[MethodId] {
        &self.unguarded_native_methods
    }

    /// Install a directly-added class (static) method, matching
    /// [`ClassGraph::class_define`]'s own bootstrap-only semantics (no cascade,
    /// no handle reallocation).
    pub fn add_class_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) -> MethodId {
        let method = self.next_method_id();
        self.graph.class_define(class, name, method);
        method
    }

    /// The dictionary half of `~defineClassMethod`: a class-side entry under
    /// `name` naming a [`MethodId`] the caller already holds. Both the class
    /// behaviour and the class-method dictionary are written.
    pub fn define_class_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>, method: MethodId) {
        self.graph.class_define(class, name, method);
    }

    /// `~inherit` -- see [`ClassGraph::inherit`]. Exposed here because R6's
    /// `mixinclass class` probe needs it: `inheritInstanceMethods` (below)
    /// never adds a superclass edge, so it cannot reach the metaclass side
    /// the way `~inherit` does.
    pub fn inherit(&mut self, class: ObjRef, mixin: ObjRef) -> Result<(), InheritRefusal> {
        self.graph.inherit(class, mixin)
    }

    /// `~inherit` with a position -- see [`ClassGraph::inherit_at`].
    pub fn inherit_at(
        &mut self,
        class: ObjRef,
        mixin: ObjRef,
        position: Option<ObjRef>,
    ) -> Result<(), InheritRefusal> {
        self.graph.inherit_at(class, mixin, position)
    }

    /// `~uninherit` -- see [`ClassGraph::uninherit`].
    pub fn uninherit(&mut self, class: ObjRef, mixin: ObjRef) -> Result<(), InheritRefusal> {
        self.graph.uninherit(class, mixin)
    }

    /// `~define` with a method -- see [`ClassGraph::define`]. The
    /// [`MethodId`] is the caller's, not minted here: `~define` is handed a
    /// `Method` object whose identity the caller already has to keep, unlike
    /// [`Self::add_instance_method`]'s bootstrap population.
    pub fn define_instance_method(
        &mut self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
        method: MethodId,
    ) {
        self.graph.define(class, name, method);
    }

    /// [`Self::define_instance_method`] of each of `methods` in turn -- see
    /// [`ClassGraph::define_all`].
    pub fn define_instance_methods_in_turn<N: AsRef<[u8]>>(
        &mut self,
        class: ObjRef,
        methods: &[(N, MethodId)],
    ) {
        self.graph.define_all(class, methods);
    }

    /// `~define` with the method omitted, and the bootstrap's method hiding -- see
    /// [`ClassGraph::hide`].
    pub fn hide_instance_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) {
        self.graph.hide(class, name);
    }

    /// `~define` with `.nil` as the method -- see [`ClassGraph::withdraw`].
    pub fn withdraw_instance_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) {
        self.graph.withdraw(class, name);
    }

    /// `~delete`, and the bootstrap's method removal -- see
    /// [`ClassGraph::delete`].
    pub fn delete_instance_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) -> bool {
        self.graph.delete(class, name)
    }

    /// `~defineMethods` -- see [`ClassGraph::define_methods`].
    pub fn define_instance_methods<N: AsRef<[u8]>>(
        &mut self,
        class: ObjRef,
        methods: &[(N, Option<MethodId>)],
    ) {
        self.graph.define_methods(class, methods);
    }

    /// A fresh [`MethodId`] that names no method yet -- what a caller
    /// installing a method object of its own needs, since the identity a
    /// dictionary entry carries is this crate's to allocate and the body
    /// behind it is not.
    pub fn mint_method_id(&mut self) -> MethodId {
        self.next_method_id()
    }

    /// Whether the class is Rexx-defined; see [`ClassGraph::is_rexx_defined`].
    pub fn is_rexx_defined(&self, class: ObjRef) -> bool {
        self.graph.is_rexx_defined(class)
    }

    /// See [`ClassGraph::set_primitive_instances`].
    pub fn set_primitive_instances(&mut self, class: ObjRef) {
        self.graph.set_primitive_instances(class);
    }

    /// See [`ClassGraph::is_primitive_behaviour`].
    pub fn is_primitive_behaviour(&self, handle: BehaviourHandle) -> bool {
        self.graph.is_primitive_behaviour(handle)
    }

    /// The Rexx-defined marking; see [`ClassGraph::set_rexx_defined`].
    pub fn set_rexx_defined(&mut self, class: ObjRef) {
        self.graph.set_rexx_defined(class);
    }

    /// `Class~inheritInstanceMethods`, the Rexx-callable method, which donates
    /// from `source`'s own *unflattened* dictionary and rewrites that
    /// dictionary's scopes as it goes. See
    /// [`ClassGraph::inherit_instance_methods`].
    pub fn inherit_instance_methods(&mut self, class: ObjRef, source: ObjRef) {
        self.graph.inherit_instance_methods(class, source);
    }

    /// See [`ClassGraph::update_subclasses_of`].
    pub fn update_subclasses_of(&mut self, class: ObjRef) {
        self.graph.update_subclasses_of(class);
    }

    /// The bootstrap's instance-method donation -- see
    /// [`ClassGraph::donate_instance_methods`], which carries why it is not
    /// [`Self::inherit_instance_methods`].
    pub fn donate_instance_methods(&mut self, class: ObjRef, source: ObjRef) {
        self.graph.donate_instance_methods(class, source);
    }

    /// See [`ClassGraph::refresh_class_behaviour`] for what it is for.
    /// Bootstrapping `.Class` is the caller.
    pub fn refresh_class_behaviour(&mut self, class: ObjRef) {
        self.graph.refresh_class_behaviour(class);
    }

    /// See [`ClassGraph::remove_from_class_behaviour`].
    pub fn remove_from_class_behaviour(&mut self, class: ObjRef, scope: ObjRef, names: &[String]) {
        self.graph.remove_from_class_behaviour(class, scope, names);
    }

    /// See [`ClassGraph::class_behaviour_is_rebuilt`].
    pub fn class_behaviour_is_rebuilt(
        &self,
        class: ObjRef,
        root: ObjRef,
        metaclass: ObjRef,
    ) -> bool {
        self.graph
            .class_behaviour_is_rebuilt(class, root, metaclass)
    }

    /// See [`ClassGraph::bootstrap_root_class_behaviour`] -- bootstrapping
    /// `.Object` needs this once, nothing else does.
    pub fn bootstrap_root_class_behaviour(&mut self, root: ObjRef, metaclass: ObjRef) {
        self.graph.bootstrap_root_class_behaviour(root, metaclass);
    }
}

/// Which bucket of the uninit table a class object with id `id` lands in.
fn uninit_bucket(id: &[u8]) -> usize {
    /// The default hash-table size, which `new_identity_table` builds the
    /// uninit table at.
    const BUCKETS: u64 = 17;
    let hash = id.iter().fold(0u64, |hash, &byte| {
        hash.wrapping_mul(31)
            .wrapping_add(i64::from(byte.cast_signed()).cast_unsigned())
    });
    usize::try_from(hash % BUCKETS).expect("below BUCKETS")
}
