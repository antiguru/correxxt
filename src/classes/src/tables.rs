//! The classes of an interpreter: how they stand to each other, the methods
//! that each has of its own, and what a message to an object or to a class
//! object finds.
//!
//! The chapter `spec/src/classes/methods.md` has the rules, `class.methods.*`.

mod names;
mod order;
mod registry;
#[cfg(test)]
mod tests;

use correxxt_core::{BehaviourHandle, MethodId, NameMap, ObjRef};
use names::{NameId, Names};
use order::{Order, Place, Slot, Stands};
use smallvec::SmallVec;
use std::cell::{Cell, OnceCell};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The source of every [`ClassRegistry::epoch`] value in the process, so that two
/// tables never share one.
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

/// A stamp of what messages find: see [`ClassRegistry::epoch`].
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Epoch(u64);

impl Epoch {
    fn fresh() -> Epoch {
        Epoch(NEXT_EPOCH.fetch_add(1, Ordering::Relaxed))
    }
}

impl Default for Epoch {
    fn default() -> Epoch {
        Epoch::fresh()
    }
}

/// Whether a class is a mixin class.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum ClassKind {
    Regular,
    Mixin,
}

/// Why [`ClassRegistry::inherit`] or [`ClassRegistry::uninherit`] changed nothing.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum InheritRefusal {
    /// `SYNTAX` 98.942: the class to inherit is no mixin class.
    NotAMixin,
    /// `SYNTAX` 98.944: one of the two classes is behind the other already.
    Recursive,
    /// `SYNTAX` 98.943: the class doesn't have the mixin class's base class,
    /// which this names, behind it.
    BaseClass(ObjRef),
    /// `SYNTAX` 98.945: this class, named as the place for the mixin class or
    /// as the one to take out, is not in the list of superclasses, or stands
    /// first in it where one is to be taken out.
    NotInherited(ObjRef),
}

/// What a class's own table holds for a name.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum OwnEntry {
    Method(MethodId),
    /// The name is hidden, and `Class~method` answers `.nil` for it
    /// (`class.methods.hidden`).
    Hidden,
    /// The name is hidden, and `Class~method` finds no entry for it.
    Withdrawn,
}

/// The methods of one kind that a class has of its own.
type Table = NameMap<NameId, OwnEntry>;

/// Registry copies share a class's method tables until one changes. Only
/// name and method numbers live here. Each registry counts its own holders
/// of those names and invalidates its own searches.
#[derive(Clone, Default)]
struct Methods {
    instance: Table,
    class: Table,
    /// See [`ClassRegistry::put_in_front`].
    front: Table,
}

/// Keep up to two superclasses (a base and a mixin, for example)
/// inline so copying a short list needs no separate allocation.
type Superclasses = SmallVec<[ObjRef; 2]>;

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Superclasses>() <= size_of::<Vec<ObjRef>>());

/// One class.
#[derive(Clone)]
struct ClassRecord {
    class: ObjRef,
    superclasses: Superclasses,
    /// What [`ClassRegistry::subclasses`] answers.
    subclasses: Vec<ObjRef>,
    /// The classes whose orders are made from the orders of this one, once for
    /// each place that it has among their superclasses, as their metaclass or
    /// as the maker of a plain class.
    followers: Vec<Slot>,
    /// The class that it was made from. It need not be the first of
    /// `superclasses`, nor stay among them.
    made_from: Option<ObjRef>,
    /// The metaclass that made it, while it is plain.
    made_by: Option<ObjRef>,
    metaclass: ObjRef,
    class_of: ObjRef,
    /// The base class of a mixin class, `None` for any other class.
    mixin_base: Option<ObjRef>,
    is_metaclass: bool,
    is_abstract: bool,
    is_library: bool,
    is_direct: bool,
    /// See [`ClassRegistry::has_own_kind`].
    has_own_kind: bool,
    uninit_done: bool,
    /// The turn of the class among those whose class object finds a method
    /// `UNINIT`, given when it first finds one. A class that finds none any more
    /// keeps its turn for the case that it does again.
    uninit_turn: Option<u64>,
    /// What [`ClassRegistry::answers_uninit`] last found, and when.
    answers_uninit: Cell<Option<(Epoch, bool)>>,
    methods: Arc<Methods>,
    instance_order: OnceCell<Order>,
    class_order: OnceCell<Order>,
}

impl ClassRecord {
    fn methods_mut(&mut self) -> &mut Methods {
        Arc::make_mut(&mut self.methods)
    }

    /// The tables that a place in an order stands for, in the order of the
    /// search, each with the class that a method in it belongs to.
    #[inline]
    fn tables(&self, stands: Stands) -> impl Iterator<Item = (ObjRef, &Table)> {
        let of_class = [(self.class, &self.methods.class)];
        let of_instances = [
            (ObjRef::NIL, &self.methods.front),
            (self.class, &self.methods.instance),
        ];
        let first = matches!(stands, Stands::ClassMethods | Stands::Both).then_some(of_class);
        let last = (stands == Stands::InstanceThenClass).then_some(of_class);
        let of_instances = stands.has_instance_methods().then_some(of_instances);
        let first = first.into_iter().flatten();
        let first = first.chain(of_instances.into_iter().flatten());
        first.chain(last.into_iter().flatten())
    }

    /// What the first of these tables that has an entry for `name` holds for
    /// it. Every search comes here, so this doesn't go through [`Self::tables`].
    #[inline]
    fn first_entry(&self, stands: Stands, name: NameId) -> Option<(ObjRef, OwnEntry)> {
        if matches!(stands, Stands::ClassMethods | Stands::Both)
            && let Some(&entry) = self.methods.class.get(&name)
        {
            return Some((self.class, entry));
        }
        if stands == Stands::ClassMethods {
            return None;
        }
        if let Some(&entry) = self.methods.front.get(&name) {
            return Some((ObjRef::NIL, entry));
        }
        if let Some(&entry) = self.methods.instance.get(&name) {
            return Some((self.class, entry));
        }
        if stands != Stands::InstanceThenClass {
            return None;
        }
        let entry = self.methods.class.get(&name)?;
        Some((self.class, *entry))
    }
}

/// What a [`BehaviourHandle`] names. The views of instances have small numbers
/// in a row, which the callers use to spread what they keep for each.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum View {
    Instances(Slot),
    ClassObject(Slot),
    /// An index into [`ClassRegistry::reduced`].
    Reduced(usize),
}

impl View {
    const CLASS_OBJECT: usize = 1 << (usize::BITS - 1);
    const REDUCED: usize = 1 << (usize::BITS - 2);

    fn handle(self) -> BehaviourHandle {
        BehaviourHandle::new(match self {
            View::Instances(slot) => slot.0,
            View::ClassObject(slot) => slot.0 | Self::CLASS_OBJECT,
            View::Reduced(at) => at | Self::REDUCED,
        })
    }

    fn of(handle: BehaviourHandle) -> View {
        let index = handle.index();
        if index & Self::CLASS_OBJECT != 0 {
            View::ClassObject(Slot(index & !Self::CLASS_OBJECT))
        } else if index & Self::REDUCED != 0 {
            View::Reduced(index & !Self::REDUCED)
        } else {
            View::Instances(Slot(index))
        }
    }
}

/// The view of the instances of a class without some of the names.
#[derive(Clone)]
struct ReducedView {
    class: Slot,
    hidden: Vec<NameId>,
}

/// The interpreter's classes, named identities, methods and what a message finds.
///
/// Every class has its own methods in tables of its own and nowhere else, so a
/// change to them is seen by every search at once. A search goes through the
/// tables of an `Order`. The orders are kept with the classes and forgotten
/// when the superclasses that they follow from change. Named creation and
/// expunging a class update both the graph and its name maps here.
#[derive(Clone)]
pub struct ClassRegistry {
    epoch: Epoch,
    ancestry: u64,
    names: Names,
    /// The name `UNINIT`, which is always held.
    uninit: NameId,
    slots: NameMap<ObjRef, Slot>,
    /// By [`Slot`]. The slot of a removed class is empty until a new class gets it.
    records: Vec<Option<ClassRecord>>,
    free: Vec<Slot>,
    next_uninit_turn: u64,
    reduced: Vec<ReducedView>,
    /// See [`ClassRegistry::take_unnamed_methods`].
    dropped: Vec<(ObjRef, MethodId)>,
    next_method: u32,
    /// The id as declared lies between the prefix and suffix of the default
    /// name. Copies of the registry share the bytes, each with its own map.
    default_names: NameMap<ObjRef, Arc<[u8]>>,
    /// The names that `objectName=` gave class objects.
    object_names: NameMap<ObjRef, Vec<u8>>,
    /// The built-in classes that `.NAME` finds, by their names in upper case.
    by_name: NameMap<Arc<str>, ObjRef>,
    /// The built-in classes that no name finds. See
    /// [`ClassRegistry::define_system_class`].
    by_system_name: NameMap<Arc<str>, ObjRef>,
    /// See [`ClassRegistry::private_native_methods`].
    private_native_methods: Vec<MethodId>,
    /// See [`ClassRegistry::protected_native_methods`].
    protected_native_methods: Vec<MethodId>,
    /// See [`ClassRegistry::unguarded_native_methods`].
    unguarded_native_methods: Vec<MethodId>,
    /// See [`ClassRegistry::native_receiver`].
    native_receivers: NameMap<MethodId, ObjRef>,
}

impl Default for ClassRegistry {
    fn default() -> ClassRegistry {
        let mut names = Names::default();
        let uninit = names.enter(b"UNINIT");
        names.hold(uninit);
        ClassRegistry {
            epoch: Epoch::default(),
            ancestry: 0,
            names,
            uninit,
            slots: NameMap::default(),
            records: Vec::new(),
            free: Vec::new(),
            next_uninit_turn: 0,
            reduced: Vec::new(),
            dropped: Vec::new(),
            next_method: 0,
            default_names: NameMap::default(),
            object_names: NameMap::default(),
            by_name: NameMap::default(),
            by_system_name: NameMap::default(),
            private_native_methods: Vec::new(),
            protected_native_methods: Vec::new(),
            unguarded_native_methods: Vec::new(),
            native_receivers: NameMap::default(),
        }
    }
}

/// How the classes are kept.
impl ClassRegistry {
    #[inline]
    fn slot(&self, class: ObjRef) -> Slot {
        self.slots[&class]
    }

    #[inline]
    fn record(&self, slot: Slot) -> &ClassRecord {
        self.records[slot.0].as_ref().expect("a class in its slot")
    }

    fn record_mut(&mut self, slot: Slot) -> &mut ClassRecord {
        self.records[slot.0].as_mut().expect("a class in its slot")
    }

    fn get(&self, class: ObjRef) -> &ClassRecord {
        self.record(self.slot(class))
    }

    fn get_mut(&mut self, class: ObjRef) -> &mut ClassRecord {
        self.record_mut(self.slot(class))
    }

    fn all(&self) -> impl Iterator<Item = &ClassRecord> {
        self.records.iter().flatten()
    }

    /// Enters a class that has no superclass, no metaclass and no maker yet.
    fn enter(&mut self, class: ObjRef) -> Slot {
        let record = ClassRecord {
            class,
            superclasses: Superclasses::new(),
            subclasses: Vec::new(),
            followers: Vec::new(),
            made_from: None,
            made_by: None,
            metaclass: class,
            class_of: class,
            mixin_base: None,
            is_metaclass: false,
            is_abstract: false,
            is_library: false,
            is_direct: false,
            has_own_kind: false,
            uninit_done: false,
            uninit_turn: None,
            answers_uninit: Cell::new(None),
            methods: Arc::default(),
            instance_order: OnceCell::new(),
            class_order: OnceCell::new(),
        };
        let slot = match self.free.pop() {
            Some(slot) => {
                self.records[slot.0] = Some(record);
                slot
            }
            None => {
                self.records.push(Some(record));
                Slot(self.records.len() - 1)
            }
        };
        let before = self.slots.insert(class, slot);
        debug_assert!(before.is_none(), "a class is entered once");
        slot
    }

    /// Makes the class in `slot` a class made from `superclass`, with the
    /// metaclass that was named for it.
    fn settle(&mut self, slot: Slot, superclass: Option<ObjRef>, named: ObjRef) {
        // `class.class.metaclass.subclass`
        let metaclass = superclass.filter(|&superclass| self.is_metaclass(superclass));
        let has_own_kind = superclass.is_some_and(|superclass| self.has_own_kind(superclass));
        let record = self.record_mut(slot);
        record.has_own_kind = has_own_kind;
        record.made_from = superclass;
        record.superclasses = superclass.into_iter().collect();
        record.is_metaclass = metaclass.is_some();
        record.metaclass = metaclass.unwrap_or(named);
        record.class_of = named;
        let (class, metaclass) = (record.class, record.metaclass);
        if let Some(superclass) = superclass {
            self.get_mut(superclass).subclasses.push(class);
            self.follow(slot, superclass);
        }
        // `Object` comes before its metaclass: see `mark_metaclass`.
        if self.slots.contains_key(&metaclass) {
            self.follow(slot, metaclass);
        }
    }

    /// Takes the class in `slot` away from its superclasses and its maker.
    fn unsettle(&mut self, slot: Slot) {
        let record = self.record_mut(slot);
        let class = record.class;
        let superclasses = std::mem::take(&mut record.superclasses);
        let maker = record.made_by.take();
        for &superclass in &superclasses {
            remove_last(&mut self.get_mut(superclass).subclasses, class);
        }
        for leader in superclasses.into_iter().chain(maker) {
            remove_last(&mut self.get_mut(leader).followers, slot);
        }
    }

    fn follow(&mut self, slot: Slot, leader: ObjRef) {
        self.get_mut(leader).followers.push(slot);
    }

    /// Forgets every order that the superclasses of the class in `slot` go
    /// into. An order is only there together with those that it was made from,
    /// so nothing that follows a class with no orders has one.
    fn forget_orders(&mut self, slot: Slot) {
        let mut changed = vec![slot];
        while let Some(slot) = changed.pop() {
            let record = self.record_mut(slot);
            let of_instances = record.instance_order.take();
            let of_class = record.class_order.take();
            if of_instances.is_some() || of_class.is_some() {
                changed.extend_from_slice(&record.followers);
            }
        }
    }

    /// Records a change to what a search can find.
    fn search_changed(&mut self) {
        self.epoch = Epoch::fresh();
    }

    /// Records a change to the entry that a table of the class in `slot` holds
    /// for `name`.
    fn entry_changed(&mut self, slot: Slot, name: NameId) {
        if name == self.uninit {
            self.give_uninit_turns(slot);
        }
        self.search_changed();
    }

    /// Records a change to which classes there are or to their superclasses.
    fn ancestry_changed(&mut self) {
        self.ancestry += 1;
        self.search_changed();
    }
}

/// Removes `item` from `list`, where it is near the end most of the time.
fn remove_last<T: Copy + PartialEq>(list: &mut Vec<T>, item: T) {
    if let Some(at) = list.iter().rposition(|&other| other == item) {
        list.remove(at);
    }
}

/// Classes, and how they stand to each other.
impl ClassRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enters `class`, a subclass or, where `kind` says so, a mixin class of
    /// `superclass`, with no methods of its own. `metaclass` is the class that
    /// was named for it or that it gets from its superclass; what
    /// [`Self::metaclass`] answers afterwards follows
    /// `class.class.metaclass.subclass`. Only `Object` has no superclass, and
    /// its metaclass is entered after it.
    fn add(
        &mut self,
        class: ObjRef,
        superclass: Option<ObjRef>,
        kind: ClassKind,
        metaclass: ObjRef,
    ) {
        let slot = self.enter(class);
        self.settle(slot, superclass, metaclass);
        if kind == ClassKind::Mixin {
            self.make_mixin(class);
        }
        self.give_uninit_turn(slot);
        self.ancestry_changed();
    }

    /// Enters `class`, which the class method `new` of the metaclass `made_by`
    /// makes (`class.class.new`): its superclass is `object`, the class
    /// `Object`, but [`Self::subclasses`] of `object` doesn't list it. A
    /// message to it finds what an instance of `made_by` finds, and nothing
    /// else: it has no `new` of its own.
    fn add_plain(&mut self, class: ObjRef, made_by: ObjRef, object: ObjRef) {
        let slot = self.enter(class);
        let record = self.record_mut(slot);
        record.superclasses.push(object);
        record.made_by = Some(made_by);
        record.metaclass = made_by;
        record.class_of = made_by;
        self.follow(slot, object);
        self.follow(slot, made_by);
        self.give_uninit_turn(slot);
        self.ancestry_changed();
    }

    /// Whether [`Self::define_plain_class`] entered `class` and [`Self::place`] hasn't
    /// been called for it.
    pub fn is_plain(&self, class: ObjRef) -> bool {
        self.get(class).made_by.is_some()
    }

    /// Makes the plain class `class` a subclass of `superclass`: from now on it
    /// is as [`Self::define_unregistered_class`] would have entered it with this superclass and
    /// metaclass, as a class that is no mixin class. Methods that it has of
    /// its own stay.
    pub fn place(&mut self, class: ObjRef, superclass: ObjRef, metaclass: ObjRef) {
        let slot = self.slot(class);
        self.forget_orders(slot);
        self.unsettle(slot);
        self.settle(slot, Some(superclass), metaclass);
        self.give_uninit_turns(slot);
        self.ancestry_changed();
    }

    /// Makes `class`, which is no mixin class yet, a mixin class of its
    /// superclass.
    pub fn make_mixin(&mut self, class: ObjRef) {
        let made_from = self
            .get(class)
            .made_from
            .expect("a mixin class is made from a class");
        let base = self.base_class(made_from);
        self.get_mut(class).mixin_base = Some(base);
    }

    /// Takes `class` out of the lists that [`Self::subclasses`] answers. It
    /// stays a class, and follows its superclasses.
    #[cfg(test)]
    fn unlist(&mut self, class: ObjRef) {
        for superclass in self.get(class).superclasses.clone() {
            remove_last(&mut self.get_mut(superclass).subclasses, class);
        }
    }

    /// Sets what [`Self::class_of`] answers for `class`, and nothing else.
    pub fn set_class_of(&mut self, class: ObjRef, of: ObjRef) {
        self.get_mut(class).class_of = of;
        // `SUPER` in a method that `enhanced` added is this class.
        self.search_changed();
    }

    /// Makes `class` a metaclass that has none behind it: `Class`.
    pub fn mark_metaclass(&mut self, class: ObjRef) {
        self.get_mut(class).is_metaclass = true;
        // `Object` was entered before its metaclass was there to be followed.
        for superclass in self.get(class).superclasses.clone() {
            let slot = self.slot(superclass);
            if self.record(slot).metaclass == class {
                self.forget_orders(slot);
                self.follow(slot, class);
            }
        }
    }

    /// Forgets the classes `dead`, which nothing uses any more, and takes them
    /// out of the subclasses of the classes that stay.
    fn remove(&mut self, dead: &[ObjRef]) {
        let mut slots: HashSet<Slot> = HashSet::with_capacity(dead.len());
        let mut leaders: HashSet<Slot> = HashSet::new();
        for class in dead {
            let Some(slot) = self.slots.remove(class) else {
                continue;
            };
            slots.insert(slot);
        }
        let mut classes: HashSet<ObjRef> = HashSet::with_capacity(slots.len());
        for &slot in &slots {
            let record = self.records[slot.0].take().expect("a class in its slot");
            for table in [
                &record.methods.instance,
                &record.methods.class,
                &record.methods.front,
            ] {
                for &name in table.keys() {
                    self.names.release(name);
                }
            }
            let named = record.superclasses.iter().chain(&record.made_by);
            leaders.extend(
                named
                    .chain([&record.metaclass])
                    .filter_map(|leader| self.slots.get(leader)),
            );
            classes.insert(record.class);
            self.free.push(slot);
        }
        for leader in leaders {
            let record = self.record_mut(leader);
            record.subclasses.retain(|class| !classes.contains(class));
            record.followers.retain(|slot| !slots.contains(slot));
        }
        self.dropped.retain(|(class, _)| !classes.contains(class));
        if !slots.is_empty() {
            self.ancestry_changed();
        }
    }

    /// `inherit`: puts `mixin` into the superclasses of `class`, in front of
    /// `before` or at the end (`class.class.inherit`). Where more than one
    /// refusal applies, the one that [`InheritRefusal`] lists first is
    /// answered.
    pub fn inherit(
        &mut self,
        class: ObjRef,
        mixin: ObjRef,
        before: Option<ObjRef>,
    ) -> Result<(), InheritRefusal> {
        let slot = self.slot(class);
        let base = match self.get(mixin).mixin_base {
            Some(base) => base,
            None => return Err(InheritRefusal::NotAMixin),
        };
        let ancestors = self.class_order(slot).classes(self);
        if ancestors.contains(&mixin)
            || self
                .class_order(self.slot(mixin))
                .classes(self)
                .contains(&class)
        {
            return Err(InheritRefusal::Recursive);
        }
        if !ancestors.contains(&base) || !self.instance_order(slot).classes(self).contains(&base) {
            return Err(InheritRefusal::BaseClass(base));
        }
        let superclasses = &self.record(slot).superclasses;
        let at = match before {
            None => superclasses.len(),
            Some(before) => superclasses
                .iter()
                .position(|&superclass| superclass == before)
                .ok_or(InheritRefusal::NotInherited(before))?,
        };
        self.forget_orders(slot);
        self.record_mut(slot).superclasses.insert(at, mixin);
        self.get_mut(mixin).subclasses.push(class);
        self.follow(slot, mixin);
        if self.has_uninit_behind(mixin) {
            self.give_uninit_turns(slot);
        }
        self.ancestry_changed();
        Ok(())
    }

    /// `uninherit`: takes `mixin` out of the superclasses of `class`
    /// (`class.class.uninherit`).
    pub fn uninherit(&mut self, class: ObjRef, mixin: ObjRef) -> Result<(), InheritRefusal> {
        if !self.is_mixin(mixin) {
            return Err(InheritRefusal::NotAMixin);
        }
        let slot = self.slot(class);
        let superclasses = &self.record(slot).superclasses;
        let at = match superclasses
            .iter()
            .position(|&superclass| superclass == mixin)
        {
            None | Some(0) => return Err(InheritRefusal::NotInherited(mixin)),
            Some(at) => at,
        };
        self.forget_orders(slot);
        self.record_mut(slot).superclasses.remove(at);
        let record = self.get_mut(mixin);
        remove_last(&mut record.subclasses, class);
        remove_last(&mut record.followers, slot);
        if self.has_uninit_behind(mixin) {
            self.give_uninit_turns(slot);
        }
        self.ancestry_changed();
        Ok(())
    }

    /// The superclass and the mixin classes of `class`, in the order of
    /// `superClasses`.
    pub fn superclasses(&self, class: ObjRef) -> &[ObjRef] {
        &self.get(class).superclasses
    }

    /// The classes that have `class` in their superclasses, the ones that only
    /// inherit it included, in the order they came to it.
    pub fn subclasses(&self, class: ObjRef) -> &[ObjRef] {
        &self.get(class).subclasses
    }

    /// What `metaClass` answers.
    pub fn metaclass(&self, class: ObjRef) -> ObjRef {
        self.get(class).metaclass
    }

    /// What `class` answers for the class object.
    pub fn class_of(&self, class: ObjRef) -> ObjRef {
        self.get(class).class_of
    }

    /// What `baseClass` answers.
    pub fn base_class(&self, class: ObjRef) -> ObjRef {
        self.get(class).mixin_base.unwrap_or(class)
    }

    /// Whether `class` is `Class` or was made from a metaclass, so that
    /// classes can be made with it.
    pub fn is_metaclass(&self, class: ObjRef) -> bool {
        self.get(class).is_metaclass
    }

    pub fn is_mixin(&self, class: ObjRef) -> bool {
        self.get(class).mixin_base.is_some()
    }

    /// Makes `class` abstract.
    pub fn mark_abstract(&mut self, class: ObjRef) {
        self.get_mut(class).is_abstract = true;
    }

    pub fn is_abstract(&self, class: ObjRef) -> bool {
        self.get(class).is_abstract
    }

    /// Records that the instances of `class`, and of every class made from it
    /// after this, are objects of a kind of their own, which only the `new` of
    /// the class makes (`class.object.new.own-kind`).
    pub fn mark_own_kind(&mut self, class: ObjRef) {
        self.get_mut(class).has_own_kind = true;
    }

    /// Whether [`Self::mark_own_kind`] marked `class` or a class that it was
    /// made from.
    pub fn has_own_kind(&self, class: ObjRef) -> bool {
        self.get(class).has_own_kind
    }

    /// Records that `class` belongs to the class library, whose classes no
    /// program changes (`class.methods.library`). It may still change here:
    /// the caller checks.
    pub fn mark_library(&mut self, class: ObjRef) {
        self.get_mut(class).is_library = true;
    }

    pub fn is_library(&self, class: ObjRef) -> bool {
        self.get(class).is_library
    }

    /// Appends the other classes that `class` keeps alive: every class that an
    /// answer about `class` can name, its subclasses excepted. Appends nothing
    /// for a class that isn't entered.
    pub fn references(&self, class: ObjRef, out: &mut Vec<ObjRef>) {
        let Some(&slot) = self.slots.get(&class) else {
            return;
        };
        let record = self.record(slot);
        out.extend(record.superclasses.iter().copied());
        out.extend([record.metaclass, record.class_of]);
        out.extend(record.made_by);
        out.extend(record.mixin_base);
    }
}

/// The methods that a class has of its own. A name counts in upper case, need
/// not be UTF-8, and may be written in any case.
impl ClassRegistry {
    /// `define` and `defineMethods`: puts `entries` into the table of the
    /// instance methods of `class`. A name keeps the last entry given for it.
    /// This is one change (`class.methods.whole`).
    pub fn define<N: AsRef<[u8]>>(&mut self, class: ObjRef, entries: &[(N, OwnEntry)]) {
        let slot = self.slot(class);
        let entries: Vec<(NameId, OwnEntry)> = entries
            .iter()
            .map(|(name, entry)| (self.enter_name(name.as_ref()), *entry))
            .collect();
        self.put(slot, &entries);
    }

    /// `delete`: takes the entry for `name` out of the table of the instance
    /// methods of `class`, and answers whether there was one.
    pub fn delete(&mut self, class: ObjRef, name: impl AsRef<[u8]>) -> bool {
        let Some(name) = self.names.get(name.as_ref()) else {
            return false;
        };
        let slot = self.slot(class);
        if !self.record(slot).methods.instance.contains_key(&name) {
            return false;
        }
        let entry = self
            .record_mut(slot)
            .methods_mut()
            .instance
            .remove(&name)
            .expect("present");
        self.names.release(name);
        self.note_dropped(slot, entry);
        self.entry_changed(slot, name);
        true
    }

    /// Puts a class method into the table of the class methods of `class`.
    pub fn define_class_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>, method: MethodId) {
        self.put_class_method(class, name.as_ref(), OwnEntry::Method(method));
    }

    /// Hides `name` in the table of the class methods of `class`: `.nil` in the
    /// third argument of `subclass`.
    pub fn hide_class_method(&mut self, class: ObjRef, name: impl AsRef<[u8]>) {
        self.put_class_method(class, name.as_ref(), OwnEntry::Hidden);
    }

    fn put_class_method(&mut self, class: ObjRef, name: &[u8], entry: OwnEntry) {
        let slot = self.slot(class);
        let name = self.enter_name(name);
        let table = &mut self.record_mut(slot).methods_mut().class;
        if table.insert(name, entry).is_some() {
            self.names.release(name);
        }
        self.entry_changed(slot, name);
    }

    /// Gives `class` an entry of its own for each one in the table of the
    /// instance methods of `from`, with the same method. An entry that `class`
    /// has for the name is replaced.
    pub fn copy_methods(&mut self, class: ObjRef, from: ObjRef) {
        let entries: Vec<(NameId, OwnEntry)> = self
            .get(from)
            .methods
            .instance
            .iter()
            .map(|(&name, &entry)| (name, entry))
            .collect();
        for &(name, _) in &entries {
            self.names.hold(name);
        }
        self.put(self.slot(class), &entries);
    }

    /// Puts methods in front of the table of the instance methods of `class`,
    /// for the class that `enhanced` makes. They belong to no class: a search
    /// that finds one names `.nil` ([`ObjRef::NIL`]) as its class, and a search
    /// that starts at a class doesn't see them. `None` hides the name. A
    /// second call for a class doesn't come.
    pub fn put_in_front<N: AsRef<[u8]>>(
        &mut self,
        class: ObjRef,
        entries: &[(N, Option<MethodId>)],
    ) {
        let slot = self.slot(class);
        for (name, method) in entries {
            let name = self.enter_name(name.as_ref());
            let entry = method.map_or(OwnEntry::Hidden, OwnEntry::Method);
            if self
                .record_mut(slot)
                .methods_mut()
                .front
                .insert(name, entry)
                .is_some()
            {
                self.names.release(name);
            }
            self.entry_changed(slot, name);
        }
    }

    /// What the table of the instance methods of `class` holds for `name`.
    pub fn own_entry(&self, class: ObjRef, name: impl AsRef<[u8]>) -> Option<OwnEntry> {
        let name = self.names.get(name.as_ref())?;
        self.get(class).methods.instance.get(&name).copied()
    }

    /// The names for which `class` has an instance method of its own. A byte
    /// that isn't UTF-8 shows as the replacement character.
    pub fn own_method_names(&self, class: ObjRef) -> BTreeSet<String> {
        self.names_with_methods(&self.get(class).methods.instance)
    }

    /// [`Self::own_method_names`] for the class methods.
    pub fn own_class_method_names(&self, class: ObjRef) -> BTreeSet<String> {
        self.names_with_methods(&self.get(class).methods.class)
    }

    /// Whether the tables of a class other than `class` hold `method`, as they
    /// can after [`Self::copy_methods`].
    pub fn is_held_by_another(&self, method: MethodId, class: ObjRef) -> bool {
        let wanted = OwnEntry::Method(method);
        self.all()
            .filter(|record| record.class != class)
            .any(|record| {
                let tables = record.tables(Stands::Both);
                tables
                    .flat_map(|(_, table)| table.values())
                    .any(|&entry| entry == wanted)
            })
    }

    /// Puts the method `new` in the place of `old`, which `class` has as its
    /// instance method `name`.
    pub fn exchange(
        &mut self,
        class: ObjRef,
        name: impl AsRef<[u8]>,
        old: MethodId,
        new: MethodId,
    ) {
        let Some(name) = self.names.get(name.as_ref()) else {
            return;
        };
        let record = self.get_mut(class);
        if record.methods.instance.get(&name) == Some(&OwnEntry::Method(old)) {
            record
                .methods_mut()
                .instance
                .insert(name, OwnEntry::Method(new));
            self.search_changed();
        }
    }

    /// The number of `name`, counted for one table entry.
    fn enter_name(&mut self, name: &[u8]) -> NameId {
        let name = self.names.enter(name);
        self.names.hold(name);
        name
    }

    /// Puts `entries`, whose names are counted for them, into the table of the
    /// instance methods of the class in `slot`.
    fn put(&mut self, slot: Slot, entries: &[(NameId, OwnEntry)]) {
        if entries.is_empty() {
            return;
        }
        self.record_mut(slot)
            .methods_mut()
            .instance
            .reserve(entries.len());
        for &(name, entry) in entries {
            let before = self
                .record_mut(slot)
                .methods_mut()
                .instance
                .insert(name, entry);
            if let Some(before) = before {
                self.names.release(name);
                if before == entry {
                    continue;
                }
                self.note_dropped(slot, before);
            }
            self.entry_changed(slot, name);
        }
    }

    /// Records that the class in `slot` has `entry` no longer.
    fn note_dropped(&mut self, slot: Slot, entry: OwnEntry) {
        let record = self.record(slot);
        if let OwnEntry::Method(method) = entry
            && !record.is_library
        {
            self.dropped.push((record.class, method));
        }
    }

    /// The names that have a method in `table`.
    fn names_with_methods(&self, table: &Table) -> BTreeSet<String> {
        table
            .iter()
            .filter(|(_, entry)| matches!(entry, OwnEntry::Method(_)))
            .map(|(&name, _)| String::from_utf8_lossy(self.names.text(name)).into_owned())
            .collect()
    }

    /// How many entries `class` has of its own, and how many names its
    /// instances and the class object together can find a method for. An
    /// estimate is enough: it weighs the class for the collector.
    pub fn weight(&self, class: ObjRef) -> (usize, usize) {
        let slot = self.slot(class);
        let entries = |places: &[Place]| -> usize {
            let tables = self.tables_of(places);
            tables.map(|(_, table)| table.len()).sum()
        };
        let own = Place {
            slot,
            stands: Stands::Both,
        };
        let found =
            entries(&self.instance_order(slot).places) + entries(&self.class_order(slot).places);
        (entries(&[own]), found)
    }
}

/// What a message finds. A view stands for one order of classes
/// (`class.methods.order`, `class.methods.class-side`) and the tables in it.
/// An object keeps the view that its class had when it was made, so a class
/// has the same two views all its life, and each follows every change
/// (`class.methods.late`).
///
/// A search answers the class whose table held the method, and the method.
impl ClassRegistry {
    fn order_of(&self, view: BehaviourHandle) -> &Order {
        match View::of(view) {
            View::Instances(slot) => self.instance_order(slot),
            View::ClassObject(slot) => self.class_order(slot),
            View::Reduced(at) => self.instance_order(self.reduced[at].class),
        }
    }

    /// Whether `view` is one of [`Self::view_without`] that hides `name`.
    fn hides(&self, view: BehaviourHandle, name: NameId) -> bool {
        match View::of(view) {
            View::Reduced(at) => self.reduced[at].hidden.contains(&name),
            View::Instances(_) | View::ClassObject(_) => false,
        }
    }

    /// The tables that `places` stand for, in the order of the search, each with
    /// the class that a method in it belongs to.
    #[inline]
    fn tables_of(&self, places: &[Place]) -> impl Iterator<Item = (ObjRef, &Table)> {
        places
            .iter()
            .flat_map(|place| self.record(place.slot).tables(place.stands))
    }

    /// `class.methods.search`: the first table with an entry for the name
    /// decides.
    fn search(&self, places: &[Place], name: NameId) -> Option<(ObjRef, MethodId)> {
        for place in places {
            let record = self.record(place.slot);
            if let Some((owner, entry)) = record.first_entry(place.stands, name) {
                return match entry {
                    OwnEntry::Method(method) => Some((owner, method)),
                    OwnEntry::Hidden | OwnEntry::Withdrawn => None,
                };
            }
        }
        None
    }

    /// Every entry of the tables of the order of `view`, in the order of the
    /// search, but for the names that the view hides.
    fn entries_of(
        &self,
        view: BehaviourHandle,
    ) -> impl Iterator<Item = (ObjRef, NameId, OwnEntry)> {
        self.tables_of(&self.order_of(view).places)
            .flat_map(|(owner, table)| {
                table
                    .iter()
                    .map(move |(&name, &entry)| (owner, name, entry))
            })
            .filter(move |&(_, name, _)| !self.hides(view, name))
    }

    /// The view of the instances of `class`.
    pub fn instance_view(&self, class: ObjRef) -> BehaviourHandle {
        View::Instances(self.slot(class)).handle()
    }

    /// The view of the class object `class`.
    pub fn class_view(&self, class: ObjRef) -> BehaviourHandle {
        View::ClassObject(self.slot(class)).handle()
    }

    /// A view of its own that is like the one of the instances of `class`,
    /// but for `names`, which are hidden in it. It is made once, for `.nil`,
    /// and need not follow later changes.
    pub fn view_without(&mut self, class: ObjRef, names: &[&str]) -> BehaviourHandle {
        let hidden = names
            .iter()
            .map(|name| self.enter_name(name.as_bytes()))
            .collect();
        let class = self.slot(class);
        self.reduced.push(ReducedView { class, hidden });
        View::Reduced(self.reduced.len() - 1).handle()
    }

    /// The search for `name` (`class.methods.search`). A hidden name is not
    /// found.
    pub fn find(
        &self,
        view: BehaviourHandle,
        name: impl AsRef<[u8]>,
    ) -> Option<(ObjRef, MethodId)> {
        let name = self.names.get(name.as_ref())?;
        if self.hides(view, name) {
            return None;
        }
        self.search(&self.order_of(view).places, name)
    }

    /// The search that starts at the class `start` (`class.methods.scoped`).
    /// Finds nothing where `start` isn't in the order.
    pub fn find_from(
        &self,
        view: BehaviourHandle,
        name: impl AsRef<[u8]>,
        start: ObjRef,
    ) -> Option<(ObjRef, MethodId)> {
        let name = self.names.get(name.as_ref())?;
        let order = self.order_of(view);
        let at = order
            .classes(self)
            .iter()
            .position(|&class| class == start)?;
        self.tables_of(&order.places[at..])
            .filter(|&(owner, _)| owner != ObjRef::NIL)
            .find_map(|(owner, table)| match table.get(&name) {
                Some(&OwnEntry::Method(method)) => Some((owner, method)),
                _ => None,
            })
    }

    /// The classes of the order, each once, the class itself first.
    pub fn order(&self, view: BehaviourHandle) -> &[ObjRef] {
        self.order_of(view).classes(self)
    }

    /// The class that follows `class` in the order: what `SUPER` is in a
    /// method of its table. `None` for the last one and for a class that isn't
    /// in the order.
    pub fn next_in_order(&self, view: BehaviourHandle, class: ObjRef) -> Option<ObjRef> {
        let order = self.order(view);
        let at = order.iter().position(|&other| other == class)?;
        order.get(at + 1).copied()
    }

    /// Every method in the tables of the order, with its name and its class, as
    /// `class.class.methods` lists them: also one that a search doesn't find
    /// because a table in front of its own has the name.
    pub fn methods_of(&self, view: BehaviourHandle) -> Vec<(Vec<u8>, ObjRef, MethodId)> {
        self.entries_of(view)
            .filter_map(|(owner, name, entry)| match entry {
                OwnEntry::Method(method) => Some((self.names.text(name).to_vec(), owner, method)),
                OwnEntry::Hidden | OwnEntry::Withdrawn => None,
            })
            .collect()
    }

    /// The names that a search finds a method for.
    pub fn method_names(&self, view: BehaviourHandle) -> BTreeSet<String> {
        let mut found: NameMap<NameId, OwnEntry> = NameMap::default();
        for (_, name, entry) in self.entries_of(view) {
            found.entry(name).or_insert(entry);
        }
        self.names_with_methods(&found)
    }

    /// Marks the view of the instances of `class`.
    pub fn mark_direct(&mut self, class: ObjRef) {
        self.get_mut(class).is_direct = true;
    }

    /// Whether [`Self::mark_direct`] marked `view`. No other view is marked,
    /// that of a subclass included.
    pub fn is_direct(&self, view: BehaviourHandle) -> bool {
        match View::of(view) {
            View::Instances(slot) => self.record(slot).is_direct,
            View::ClassObject(_) | View::Reduced(_) => false,
        }
    }

    /// A stamp that is another one after every change to what a search finds, to
    /// an order or to a class's place. A caller keeps what a search found
    /// under the stamp that it had then. No two tables in the process ever
    /// have the same one. A change to something else, as whether a class is
    /// abstract, may leave it.
    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    /// A stamp that is another one after every change to which classes there
    /// are and to anyone's superclasses, and only then.
    pub fn ancestry_stamp(&self) -> u64 {
        self.ancestry
    }
}

/// Objects and classes that get an `UNINIT` when they go
/// (`class.object.uninit`, `env.invocation.uninit`).
impl ClassRegistry {
    /// Whether the instances of `class` find a method `UNINIT`. Asked for
    /// every new object.
    pub fn answers_uninit(&self, class: ObjRef) -> bool {
        let slot = self.slot(class);
        let known = &self.record(slot).answers_uninit;
        if let Some((epoch, answer)) = known.get()
            && epoch == self.epoch
        {
            return answer;
        }
        let answer = self.finds_uninit(self.instance_order(slot));
        known.set(Some((self.epoch, answer)));
        answer
    }

    fn finds_uninit(&self, order: &Order) -> bool {
        // Only the name itself is held where no class has such a method.
        self.names.holders(self.uninit) > 1 && self.search(&order.places, self.uninit).is_some()
    }

    /// Whether a table behind `class` or behind its class object has an entry
    /// for `UNINIT`.
    fn has_uninit_behind(&self, class: ObjRef) -> bool {
        let slot = self.slot(class);
        let of_instances = self.tables_of(&self.instance_order(slot).places);
        let of_class = self.tables_of(&self.class_order(slot).places);
        let mut tables = of_instances.chain(of_class);
        self.names.holders(self.uninit) > 1
            && tables.any(|(_, table)| table.contains_key(&self.uninit))
    }

    /// Gives the class in `slot` its turn, if its class object finds a method
    /// `UNINIT` for the first time.
    fn give_uninit_turn(&mut self, slot: Slot) {
        // `Object` is entered without a metaclass, but also before any method.
        if self.names.holders(self.uninit) > 1
            && self.record(slot).uninit_turn.is_none()
            && self.finds_uninit(self.class_order(slot))
        {
            self.record_mut(slot).uninit_turn = Some(self.next_uninit_turn);
            self.next_uninit_turn += 1;
        }
    }

    /// [`Self::give_uninit_turn`] for a class and every one that follows it, after
    /// a change to all of them at once: the
    /// class itself comes first, then its subclasses, the last one made first,
    /// each with its own directly behind it.
    fn give_uninit_turns(&mut self, slot: Slot) {
        let mut waiting = vec![slot];
        let mut met = HashSet::new();
        while let Some(slot) = waiting.pop() {
            if met.insert(slot) {
                self.give_uninit_turn(slot);
                waiting.extend_from_slice(&self.record(slot).followers);
            }
        }
    }

    /// Whether the class object `class` finds a method `UNINIT` and hasn't got
    /// that message yet.
    pub fn owes_uninit(&self, class: ObjRef) -> bool {
        let slot = self.slot(class);
        !self.record(slot).uninit_done && self.finds_uninit(self.class_order(slot))
    }

    /// Records that the class object `class` has got its `UNINIT`.
    pub fn uninit_done(&mut self, class: ObjRef) {
        self.get_mut(class).uninit_done = true;
    }

    /// Every class for which [`Self::owes_uninit`] holds, in the order in which
    /// they came to have the method, and records them all as done. The program
    /// is ending, so this need not be quick. [`Self::take_owed_uninits`] adds
    /// the class-name ordering used for the message.
    fn take_owed_by_turn(&mut self) -> Vec<ObjRef> {
        let mut owed: Vec<(Option<u64>, ObjRef)> = self
            .all()
            .filter(|record| self.owes_uninit(record.class))
            .map(|record| (record.uninit_turn, record.class))
            .collect();
        owed.sort_unstable_by_key(|&(turn, _)| turn);
        for &(_, class) in &owed {
            self.uninit_done(class);
        }
        owed.into_iter().map(|(_, class)| class).collect()
    }
}

/// Methods that a program's class no longer holds. The rest of the interpreter
/// keeps an object for such a method, and lets it go once no table names the
/// method. It asks at a collection.
impl ClassRegistry {
    /// Whether [`Self::define`] or [`Self::delete`] took a method out of the
    /// table of a class that isn't of the library since the last
    /// [`Self::take_unnamed_methods`].
    pub fn has_dropped_methods(&self) -> bool {
        !self.dropped.is_empty()
    }

    /// Answers those methods, but for the ones that some table still holds,
    /// each once with the class that dropped it, sorted by class, and forgets
    /// them all. A program that defines the same method over and over can have
    /// dropped hundreds, and the tables of the library hold thousands of
    /// methods, so don't compare each with each.
    pub fn take_unnamed_methods(&mut self) -> Vec<(ObjRef, MethodId)> {
        let mut dropped = std::mem::take(&mut self.dropped);
        if dropped.is_empty() {
            return dropped;
        }
        let mut unnamed: HashSet<MethodId> = dropped.iter().map(|&(_, method)| method).collect();
        for record in self.all() {
            for (_, table) in record.tables(Stands::Both) {
                for entry in table.values() {
                    if let OwnEntry::Method(method) = entry {
                        unnamed.remove(method);
                    }
                }
            }
        }
        dropped.retain(|(_, method)| unnamed.contains(method));
        dropped.sort_unstable_by_key(|&(class, method)| (class.bits(), method.0));
        dropped.dedup();
        dropped
    }

    /// Records `method` of `class` as dropped again, because it is still
    /// running.
    pub fn drop_later(&mut self, class: ObjRef, method: MethodId) {
        self.dropped.push((class, method));
    }

    /// Forgets the dropped methods.
    pub fn forget_dropped_methods(&mut self) {
        self.dropped.clear();
    }
}
