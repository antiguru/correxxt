//! The orders in which tables are searched: `class.methods.order` for the
//! instances of a class and `class.methods.class-side` for the class object.

use super::ClassRegistry;
use correxxt_core::ObjRef;
use std::cell::OnceCell;
use std::sync::Arc;

/// Where a class is kept in [`ClassRegistry`].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Slot(pub(super) usize);

/// Which methods of a class a place in an order stands for.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Stands {
    InstanceMethods,
    ClassMethods,
    /// Both, the class methods first.
    Both,
    /// Both, the instance methods first.
    InstanceThenClass,
}

impl Stands {
    pub(super) fn has_instance_methods(self) -> bool {
        self != Stands::ClassMethods
    }

    /// What a place that stood for this and comes again further back, where it
    /// stands for `later`, is left with (`class.methods.class-side.roles`).
    fn and_later(self, later: Stands) -> Stands {
        match (self, later) {
            (Stands::InstanceMethods | Stands::InstanceThenClass, Stands::ClassMethods) => {
                Stands::InstanceThenClass
            }
            _ => later,
        }
    }
}

/// One class in an order.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) struct Place {
    pub(super) slot: Slot,
    pub(super) stands: Stands,
}

/// The classes of an order, first to last, each once.
pub(super) struct Order {
    pub(super) places: Arc<[Place]>,
    /// Only searches by class object need this view. A copy resolves the
    /// slots in its own registry, so no object handles are shared.
    classes: OnceCell<Box<[ObjRef]>>,
}

impl Clone for Order {
    fn clone(&self) -> Self {
        Order {
            places: Arc::clone(&self.places),
            classes: OnceCell::new(),
        }
    }
}

impl Order {
    fn new(places: Vec<Place>) -> Self {
        Order {
            places: places.into(),
            classes: OnceCell::new(),
        }
    }

    pub(super) fn classes(&self, tables: &ClassRegistry) -> &[ObjRef] {
        self.classes.get_or_init(|| {
            self.places
                .iter()
                .map(|p| tables.record(p.slot).class)
                .collect()
        })
    }
}

impl ClassRegistry {
    /// The order of the instances of the class in `slot`.
    ///
    /// Orders are worked out when they are asked for, each from those of the
    /// classes that it starts from, which are therefore all worked out before
    /// it. [`Self::forget_orders`] relies on that.
    #[inline]
    pub(super) fn instance_order(&self, slot: Slot) -> &Order {
        self.record(slot)
            .instance_order
            .get_or_init(|| Order::new(self.instance_places(slot)))
    }

    /// The order of the class object of the class in `slot`.
    #[inline]
    pub(super) fn class_order(&self, slot: Slot) -> &Order {
        self.record(slot)
            .class_order
            .get_or_init(|| Order::new(self.class_places(slot)))
    }

    /// `class.methods.order`.
    #[cold]
    fn instance_places(&self, slot: Slot) -> Vec<Place> {
        let mut places = vec![Place {
            slot,
            stands: Stands::InstanceMethods,
        }];
        let superclasses = &self.record(slot).superclasses;
        for &superclass in superclasses {
            places.extend_from_slice(&self.instance_order(self.slot(superclass)).places);
        }
        // One superclass alone brings no class twice.
        if superclasses.len() > 1 {
            keep_last(&mut places);
        }
        places
    }

    /// `class.methods.class-side`, with `.roles` and `.root` for what each
    /// place stands for.
    #[cold]
    fn class_places(&self, slot: Slot) -> Vec<Place> {
        let record = self.record(slot);
        if let Some(maker) = record.made_by {
            return self.instance_order(self.slot(maker)).places.to_vec();
        }
        let itself = Place {
            slot,
            stands: self.stands_as_superclass(slot),
        };
        let mut places = vec![itself];
        if self.has_metaclass_of_superclass(slot) {
            let superclass = self.slot(record.superclasses[0]);
            places.extend_from_slice(&self.class_order(superclass).places);
            return places;
        }
        // The metaclass of a metaclass is its superclass, which brings each of
        // these classes for its class methods.
        if !record.is_metaclass {
            places.extend_from_slice(&self.instance_order(self.slot(record.metaclass)).places);
        }
        for &superclass in &record.superclasses {
            places.extend_from_slice(&self.class_order(self.slot(superclass)).places);
        }
        keep_last(&mut places);
        for place in &mut places {
            // `Class` is behind itself, as the metaclass of `Object`, and stands
            // there as itself. `Object` stands for both everywhere, also where
            // it comes from the class side of a plain class.
            if place.slot == slot || self.is_root(place.slot) {
                place.stands = self.stands_as_superclass(place.slot);
            }
        }
        places
    }

    /// What a class stands for where the class-side order has it as itself, as
    /// a superclass or as a mixin class.
    fn stands_as_superclass(&self, slot: Slot) -> Stands {
        let record = self.record(slot);
        if self.is_root(slot) || record.metaclass == record.class {
            Stands::Both
        } else {
            Stands::ClassMethods
        }
    }

    /// Whether the class is `Object`.
    fn is_root(&self, slot: Slot) -> bool {
        self.record(slot).superclasses.is_empty()
    }

    /// Whether the class-side order is the class and then the order of its only
    /// superclass, because that has all classes of the metaclass too. It is so
    /// for nearly every class.
    fn has_metaclass_of_superclass(&self, slot: Slot) -> bool {
        let record = self.record(slot);
        let [superclass] = record.superclasses[..] else {
            return false;
        };
        let superclass = self.record(self.slot(superclass));
        superclass.made_by.is_none()
            && superclass.metaclass == record.metaclass
            && record.metaclass != record.class
    }
}

/// Leaves each class its last place only, with what it stands for there and
/// the instance methods of an earlier place (`class.methods.class-side.roles`).
fn keep_last(places: &mut Vec<Place>) {
    let mut kept: Vec<Place> = Vec::with_capacity(places.len());
    for &place in places.iter() {
        let stands = match kept.iter().position(|k| k.slot == place.slot) {
            Some(at) => kept.remove(at).stands.and_later(place.stands),
            None => place.stands,
        };
        kept.push(Place { stands, ..place });
    }
    *places = kept;
}
