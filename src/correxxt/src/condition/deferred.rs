//! A failed send's condition object, built when a program first asks for it.
//!
//! One condition can end many sends, each made by the method the one before
//! it runs, and each message answers an object of its own that names every
//! level of the stack (`r[class.message.errorcondition.fixed]`). Most programs
//! read none of them. So a settled message holds a *record* in place of its
//! object: what the object is built from, taken when the send was settled. The
//! records of sends that one condition ended share the frames, so that each
//! costs only the levels between it and the one before. The object that a
//! record builds is the one that would have been built when the send was
//! settled, and shares nothing with another message's that it would not have
//! shared then.
//!
//! A record is an array no program can reach, with a [`Settled`] beside it for
//! what is not an object.

use correxxt_core::{BehaviourId, Body, Decoded, ObjRef};

use super::Unwound;
use crate::Interp;
use crate::activation::ActivationId;
use crate::dispatch::context::{self, LiveLevel};
use crate::dispatch::{MESSAGE_CONDITION, MESSAGE_RECORD};
use crate::error::{Failure, FailureSites, Raised};
use crate::plan::{Package, ProgramId};

/// The places of a record's objects. The packages it names follow them.
mod slot {
    /// The first node of the chain of running levels.
    pub(super) const RUNNING: usize = 0;
    /// The last node of the chain of levels left.
    pub(super) const LEFT: usize = 1;
    pub(super) const ADDITIONAL: usize = 2;
    pub(super) const RESULT: usize = 3;
    pub(super) const DESCRIPTION: usize = 4;
    pub(super) const RC: usize = 5;
}

/// What a record holds that is not an object.
pub(crate) struct Settled {
    raised: Raised,
    sites: FailureSites,
    origin: Option<(Package, Option<usize>)>,
    propagated: bool,
    reraised: bool,
    /// The program that ran, and its line.
    program: Option<ProgramId>,
    line: usize,
}

/// The stack as it stood when a send was settled, for the condition object
/// built from the send's record.
pub(super) struct Stack {
    pub(super) program: Option<ProgramId>,
    pub(super) line: usize,
    /// The frames of the running levels, innermost first.
    pub(super) frames: Vec<ObjRef>,
}

impl Interp {
    /// Whether the condition object of the sends `raised` ended can wait. One
    /// that a condition object was given for is a copy of that object, and
    /// one for a trace line's delivery names the levels of another activity.
    pub(super) fn defers_settlement(&self) -> bool {
        self.activity.reraised_object.is_none()
            && self.activity.pending_entries.is_none()
            && self.delivery_owner().is_none()
    }

    /// The record of the condition object of the sends `raised` ended.
    pub(crate) fn settlement_record(&mut self, raised: &Raised) -> Result<ObjRef, Failure> {
        // Frames are built with the room a condition object is.
        self.within_stack_margin(|interp| interp.settlement_record_in_room(raised))
    }

    fn settlement_record_in_room(&mut self, raised: &Raised) -> Result<ObjRef, Failure> {
        let running = self.running_frames()?;
        let left = self.left_frames();
        let program = self.running_code();
        let origin = self.activity.failure_origin;
        let mut packages = Vec::new();
        for package in [
            origin.map(|(package, _)| package),
            program.map(Package::Program),
        ]
        .into_iter()
        .flatten()
        {
            let package = self.package_object(package)?;
            self.roots.activity_mut().push_temp(package);
            packages.push(Some(package));
        }
        let activity = &mut self.activity;
        let mut slots = vec![
            running,
            left,
            activity.pending_additional.take(),
            activity.pending_result.take(),
            activity.pending_description.take(),
            activity.pending_rc.take(),
        ];
        slots.append(&mut packages);
        let settled = Settled {
            raised: raised.clone(),
            sites: activity.failure_sites.clone(),
            origin,
            propagated: activity.failure_propagated.level,
            reraised: activity.failure_reraised,
            program,
            line: activity.clause_state.line(),
        };
        for &object in slots.iter().flatten() {
            self.roots.activity_mut().push_temp(object);
        }
        let record = self.unseen_array(slots);
        self.settled_records
            .insert(record, std::rc::Rc::new(settled));
        Ok(record)
    }

    /// The frames of the running levels, as a chain with a node for each
    /// activation, innermost first: the next node, the activation's identity,
    /// and the frames that [`context::live_levels`] lists for it.
    ///
    /// No level outside an activation has run since the activation began, so
    /// what the chain made last holds of those levels is still so.
    fn running_frames(&mut self) -> Result<Option<ObjRef>, Failure> {
        let mut last = self
            .activity
            .settled_running
            .filter(|&node| self.is_live(node));
        if let Some(node) = last {
            self.roots.activity_mut().push_temp(node);
        }
        // Each activation not in the chain, with its frames.
        let mut made: Vec<(ActivationId, Vec<Option<ObjRef>>)> = Vec::new();
        let outside = 'found: loop {
            // As many again each time, so that a stack with no chain yet is
            // walked a few times and not once for each activation.
            let levels = context::live_levels_of(self, made.len(), made.len().max(1));
            if levels.is_empty() {
                break None;
            }
            let mut levels = levels.into_iter().peekable();
            while levels.peek().is_some() {
                let mut frames = Vec::new();
                let mut activation = None;
                // An activation's levels end with it and what entered it.
                while let Some(level) = levels.next_if(|level| {
                    activation.is_none() || matches!(level, LiveLevel::Entering(_))
                }) {
                    let frame = context::build_live_frame(self, level)?;
                    self.roots.activity_mut().push_temp(frame);
                    frames.push(Some(frame));
                    if let LiveLevel::Activation(depth) = level {
                        activation = self.frame_at(depth).map(|activation| activation.id);
                    }
                }
                // The levels of what an instance's host called come without the
                // activation of the root they are above.
                let activation = activation
                    .or_else(|| self.frames().last().map(|root| root.id))
                    .expect("each level belongs to an activation");
                made.push((activation, frames));
                while let Some(node) = last
                    && self.node_activation(node) > activation
                {
                    last = self.next_node(node);
                }
                if let Some(node) = last
                    && self.node_activation(node) == activation
                {
                    break 'found self.next_node(node);
                }
            }
        };
        let mut chain = outside;
        for (activation, mut frames) in made.into_iter().rev() {
            let identity = i64::try_from(activation.0)
                .ok()
                .and_then(ObjRef::small_int)
                .expect("fewer activations than small integers");
            let mut slots = vec![chain, Some(identity)];
            slots.append(&mut frames);
            chain = Some(self.unseen_array(slots));
        }
        self.activity.settled_running = chain;
        Ok(chain)
    }

    /// The frames of the levels the failure has left, as a chain from the
    /// outermost in: the node of the level inside, and the frame. The levels
    /// are left one after the other, so the chain made last is the inner part
    /// of this one while it is for the same failure: a frame is of one level
    /// of one failure, and only levels inside all others are put before it.
    fn left_frames(&mut self) -> Option<ObjRef> {
        let last = self.activity.settled_left.filter(|&(node, count)| {
            self.is_live(node)
                && self.activity.failure_frames.get(count - 1).copied() == self.node_frame(node)
        });
        let (mut chain, kept) = match last {
            Some((node, count)) => {
                self.roots.activity_mut().push_temp(node);
                (Some(node), count)
            }
            None => (None, 0),
        };
        let count = self.activity.failure_frames.len();
        for at in kept..count {
            let frame = self.activity.failure_frames[at];
            chain = Some(self.unseen_array(vec![chain, Some(frame)]));
        }
        self.activity.settled_left = chain.map(|node| (node, count));
        chain
    }

    fn is_live(&self, object: ObjRef) -> bool {
        self.heap.peek(object).is_some()
    }

    fn next_node(&self, node: ObjRef) -> Option<ObjRef> {
        self.array_slots(node).and_then(|slots| slots[0])
    }

    fn node_frame(&self, node: ObjRef) -> Option<ObjRef> {
        self.array_slots(node).and_then(|slots| slots[1])
    }

    fn node_activation(&self, node: ObjRef) -> ActivationId {
        match self.node_frame(node).map(ObjRef::decode) {
            Some(Decoded::SmallInt(identity)) => ActivationId(identity.cast_unsigned()),
            _ => unreachable!("a node of running levels names its activation"),
        }
    }

    /// An array for this module alone, rooted as a temp.
    fn unseen_array(&mut self, slots: Vec<Option<ObjRef>>) -> ObjRef {
        let array = self.alloc_charged(BehaviourId::ARRAY, Body::array(slots));
        self.roots.activity_mut().push_temp(array);
        array
    }

    /// The condition object `message` answers, or `None` where it has none:
    /// built now where the message still holds its record.
    pub(crate) fn message_condition(&mut self, message: ObjRef) -> Result<Option<ObjRef>, Failure> {
        let Some(record) = self.native_entry(message, MESSAGE_RECORD) else {
            return Ok(self.native_entry(message, MESSAGE_CONDITION));
        };
        let frame = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(message);
        self.roots.activity_mut().push_temp(record);
        let built = self.condition_of_record(record);
        if let Ok(object) = built {
            self.remove_native_entry(message, MESSAGE_RECORD);
            self.set_native_entry(message, MESSAGE_CONDITION, object);
        }
        self.roots.activity_mut().pop_frame(frame);
        built.map(Some)
    }

    /// The condition object `record`, which the caller roots, stands for.
    pub(super) fn condition_of_record(&mut self, record: ObjRef) -> Result<ObjRef, Failure> {
        let settled = self
            .settled_records
            .get(&record)
            .cloned()
            .expect("a live record has what it holds beside it");
        let slots = self.array_slots_of(record).unwrap_or_default();
        let mut left = Vec::new();
        let mut node = slots[slot::LEFT];
        while let Some(at) = node {
            left.extend(self.node_frame(at));
            node = self.next_node(at);
        }
        left.reverse();
        let mut frames = Vec::new();
        let mut node = slots[slot::RUNNING];
        while let Some(at) = node {
            let of_activation = self.array_slots_of(at).unwrap_or_default();
            for &frame in of_activation[2..].iter().flatten() {
                // A level that still ran got a frame of its own in each
                // object, where one the condition has left has one frame.
                let frame = context::copy_of_live_frame(self, frame);
                self.roots.activity_mut().push_temp(frame);
                frames.push(frame);
            }
            node = self.next_node(at);
        }
        let stack = Stack {
            program: settled.program,
            line: settled.line,
            frames,
        };
        let unwound = Unwound {
            sites: &settled.sites,
            frames: left,
            origin: settled.origin,
            propagated: settled.propagated,
            reraised: settled.reraised,
        };
        // The builder takes what the raise supplied from the activity, where
        // another condition's may wait.
        let supplied = [
            slots[slot::ADDITIONAL],
            slots[slot::RESULT],
            slots[slot::DESCRIPTION],
            slots[slot::RC],
            None,
        ];
        let aside = self.activity.swap_supplied(supplied);
        for &object in aside.iter().flatten() {
            self.roots.activity_mut().push_temp(object);
        }
        let built = self.within_stack_margin(|interp| {
            interp.build_condition_object_in_room(
                &settled.raised,
                None,
                false,
                Some(&unwound),
                Some(&stack),
            )
        });
        self.activity.swap_supplied(aside);
        built
    }
}
