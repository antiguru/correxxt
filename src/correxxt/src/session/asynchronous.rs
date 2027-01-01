//! A Wasm host can answer an external routine later. Only the scheduler
//! waits for completions. The waiting activity retains its normal Rexx
//! frame and the host never holds a reference into the heap.

use std::time::{Duration, Instant};

use correxxt_core::ObjRef;
use rustc_hash::FxHashMap;

use super::{HostError, Scalar, Session};
use crate::dispatch::NativeStarted;
use crate::error::Raised;
use crate::run::Started;
use crate::scheduler::{ActivityId, ParkReason, Scheduler};
use crate::{Failure, Interp};

pub type Answer = Result<Option<Scalar>, HostError>;

pub enum Reply {
    Ready(Option<Scalar>),
    /// A ticket unique among this host's outstanding calls.
    Pending(u32),
}

pub trait Host: Sync {
    fn call(&self, id: u32, args: &[Option<Scalar>]) -> Result<Reply, HostError>;
    /// Take one completion, or return None when the scheduler's timer
    /// expires. Zero gives the event loop a turn, None waits indefinitely.
    fn wait(&self, timeout: Option<Duration>) -> Result<Option<(u32, Answer)>, HostError>;
    fn discard(&self, ticket: u32);
}

impl Session {
    /// Bind this session to a single source of completions.
    pub fn with_async_host(host: &'static dyn Host) -> Result<Self, super::Error> {
        let mut session = Self::new()?;
        session.interp.activities.host.source = Some(host);
        Ok(session)
    }

    /// Register a routine served by the host supplied to `with_async_host`.
    pub fn register_async(&mut self, name: &[u8], id: u32) {
        self.interp
            .register_host_function(name, crate::exits::Registered::Async(id));
    }
}

#[derive(Default)]
pub(crate) struct Waits {
    source: Option<&'static dyn Host>,
    waiting: FxHashMap<u32, ActivityId>,
    calls: FxHashMap<ActivityId, Call>,
    next_turn: Option<Instant>,
}

struct Call {
    name: Vec<u8>,
    subroutine: bool,
    ticket: u32,
    answer: Option<Answer>,
}

impl Waits {
    pub(crate) fn waiters(&self) -> impl Iterator<Item = ActivityId> + '_ {
        self.waiting.values().copied()
    }

    pub(crate) fn pending(&self) -> bool {
        !self.waiting.is_empty()
    }

    pub(crate) fn cancel(&mut self, id: ActivityId) {
        if let Some(call) = self.calls.remove(&id)
            && self.waiting.remove(&call.ticket).is_some()
            && let Some(host) = self.source
        {
            host.discard(call.ticket);
        }
    }
}

impl Interp {
    pub(crate) fn start_host(
        &mut self,
        name: &[u8],
        subroutine: bool,
        id: u32,
        args: &[Option<Scalar>],
    ) -> Result<Started<Option<ObjRef>>, Failure> {
        let host = self
            .activities
            .host
            .source
            .ok_or_else(|| Raised::routine_failed(name))?;
        let reply = host
            .call(id, args)
            .map_err(|_| Raised::routine_failed(name))?;
        let ticket = match reply {
            Reply::Ready(value) => {
                return self.host_answer(name, subroutine, value).map(Started::Ran);
            }
            Reply::Pending(ticket) => ticket,
        };
        let activity = self.running_activity();
        if !self.activities.host.pending() {
            self.activities.host.next_turn = Some(self.now() + crate::timer::SLICE_LENGTH);
        }
        let waits = &mut self.activities.host;
        waits.waiting.insert(ticket, activity);
        waits.calls.insert(
            activity,
            Call {
                name: name.to_vec(),
                subroutine,
                ticket,
                answer: None,
            },
        );
        match self.park_native(ParkReason::Host, Self::resume_host, ObjRef::NIL)? {
            NativeStarted::Ran(value) => Ok(Started::Ran(value)),
            NativeStarted::Entered(_) => Ok(Started::Entered),
        }
    }

    fn resume_host(&mut self, _: ObjRef) -> Result<Option<ObjRef>, Failure> {
        let activity = self.running_activity();
        let call = self
            .activities
            .host
            .calls
            .remove(&activity)
            .expect("parked host call");
        let value = call
            .answer
            .unwrap_or(Err(HostError))
            .map_err(|_| Raised::routine_failed(&call.name))?;
        self.host_answer(&call.name, call.subroutine, value)
    }

    pub(crate) fn host_turn_due(&self) -> bool {
        let waits = &self.activities.host;
        waits.pending() && waits.next_turn.is_some_and(|due| self.now() >= due)
    }

    pub(crate) fn poll_host(&mut self, timeout: Option<Duration>) {
        let Some(host) = self.activities.host.source else {
            return;
        };
        let result = host.wait(timeout);
        self.activities.host.next_turn = Some(self.now() + crate::timer::SLICE_LENGTH);
        match result {
            Ok(None) => {}
            Ok(Some((ticket, answer))) => self.complete_host(ticket, answer),
            Err(_) => {
                // A transport failure affects every waiter on the device.
                let tickets = self
                    .activities
                    .host
                    .waiting
                    .keys()
                    .copied()
                    .collect::<Vec<_>>();
                for ticket in tickets {
                    host.discard(ticket);
                    self.complete_host(ticket, Err(HostError));
                }
            }
        }
    }

    fn complete_host(&mut self, ticket: u32, answer: Answer) {
        let waits = &mut self.activities.host;
        if let Some(id) = waits.waiting.remove(&ticket) {
            if let Some(call) = waits.calls.get_mut(&id) {
                call.answer = Some(answer);
            }
            self.unpark(id);
        }
    }
}
