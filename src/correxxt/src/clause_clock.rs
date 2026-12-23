//! The clock that DATE and TIME read in one activation: the one moment that a
//! clause has (bif.index.dt.stamp), and the elapsed time that TIME answers for E
//! and R (bif.time.elapsed.*).
//!
//! Both rules speak of clauses, so the state does too: what the clause that runs
//! goes by, and what the clauses after it count elapsed time from. A start or a
//! reset sets the second at once and leaves with the first what the clause itself
//! counts from, so every call in one clause answers the same figure and a new
//! clause has nothing to take over.

/// A moment that has not come: it is later than every reading of the system's clock.
const NOT_YET: i64 = i64::MAX;

/// The clock of one activation. Moments are microseconds since 0001-01-01T00:00:00
/// UTC and never negative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClauseClock {
    /// What the clause that runs goes by, one of three in one word, because every
    /// call copies it:
    /// - [`NOT_YET`]: the clause has asked for no moment;
    /// - a moment: its own, and it counts from [`next_from`](Self::next_from);
    /// - the complement of a moment, so a negative number: the clause has started or
    ///   reset the clock. Its own moment is `next_from`, and it counts from the one
    ///   complemented here.
    clause: i64,
    /// What the clauses after this one count from, [`NOT_YET`] until a call of E or
    /// R starts the clock.
    next_from: i64,
}

impl Default for ClauseClock {
    fn default() -> ClauseClock {
        ClauseClock {
            clause: NOT_YET,
            next_from: NOT_YET,
        }
    }
}

impl ClauseClock {
    /// Begins a clause, which has no moment before it asks for one.
    #[inline(always)]
    pub(crate) fn begin_clause(&mut self) {
        self.clause = NOT_YET;
    }

    /// The moment of the clause that runs, or `None` when it has asked for none.
    #[inline]
    pub(crate) fn moment(&self) -> Option<i64> {
        match self.clause {
            NOT_YET => None,
            0.. => Some(self.clause),
            _ => Some(self.next_from),
        }
    }

    /// Gives the clause that runs its moment, which it has not had.
    pub(crate) fn set_moment(&mut self, moment: i64) {
        debug_assert!(self.clause == NOT_YET && moment >= 0);
        self.clause = moment;
    }

    /// The microseconds that E and R answer in a clause that has its moment, or
    /// `None` in the clause that starts the clock. A clock whose start is later
    /// than the clause, because the system's clock was set back, starts anew.
    pub(crate) fn elapsed(&mut self) -> Option<i64> {
        let (moment, from) = if self.clause < 0 {
            (self.next_from, !self.clause)
        } else {
            (self.clause, self.next_from)
        };
        if from > moment {
            self.reset();
            return None;
        }
        Some(moment - from)
    }

    /// Has the clauses after this one count from its moment. A second reset in the
    /// clause changes nothing.
    pub(crate) fn reset(&mut self) {
        if self.clause >= 0 {
            (self.clause, self.next_from) = (!self.next_from, self.clause);
        }
    }

    /// The clock that a label of the program begins with when a clause of this
    /// activation calls it (bif.time.elapsed.scope): the elapsed time goes on, and
    /// the callee's clauses have moments of their own (bif.index.dt.stamp.scope).
    pub(crate) fn for_label(&self) -> ClauseClock {
        ClauseClock {
            next_from: self.next_from,
            ..ClauseClock::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClauseClock;

    /// Begins a clause at `moment` and answers its clock.
    fn clause(clock: &mut ClauseClock, moment: i64) -> &mut ClauseClock {
        clock.begin_clause();
        assert_eq!(clock.moment(), None);
        clock.set_moment(moment);
        assert_eq!(clock.moment(), Some(moment));
        clock
    }

    #[test]
    fn the_clause_that_starts_the_clock_answers_the_start_throughout() {
        let mut clock = ClauseClock::default();
        let first = clause(&mut clock, 100);
        assert_eq!(first.elapsed(), None);
        first.reset();
        assert_eq!(first.elapsed(), None);
        assert_eq!(clause(&mut clock, 100).elapsed(), Some(0));
        assert_eq!(clause(&mut clock, 130).elapsed(), Some(30));
    }

    #[test]
    fn a_reset_waits_for_the_next_clause_and_counts_from_its_own() {
        let mut clock = ClauseClock::default();
        clause(&mut clock, 100).elapsed();
        let second = clause(&mut clock, 130);
        second.reset();
        assert_eq!(second.elapsed(), Some(30));
        second.reset();
        assert_eq!((second.elapsed(), second.moment()), (Some(30), Some(130)));
        // A clause that reads the clock for something else moves nothing.
        clause(&mut clock, 140);
        assert_eq!(clause(&mut clock, 150).elapsed(), Some(20));
    }

    #[test]
    fn a_moment_alone_starts_no_elapsed_time() {
        let mut clock = ClauseClock::default();
        clause(&mut clock, 100);
        assert_eq!(clause(&mut clock, 130).elapsed(), None);
    }

    #[test]
    fn a_system_clock_set_back_starts_the_elapsed_time_anew() {
        let mut clock = ClauseClock::default();
        clause(&mut clock, 100).elapsed();
        let earlier = clause(&mut clock, 40);
        assert_eq!(earlier.elapsed(), None);
        assert_eq!(earlier.elapsed(), None);
        assert_eq!(clause(&mut clock, 45).elapsed(), Some(5));
    }

    #[test]
    fn a_label_goes_on_from_its_callers_clock_as_the_call_finds_it() {
        let mut clock = ClauseClock::default();
        assert_eq!(clause(&mut clock.for_label(), 90).elapsed(), None);
        clause(&mut clock, 100).elapsed();
        let caller = clause(&mut clock, 130);
        let mut before = caller.for_label();
        assert_eq!(clause(&mut before, 135).elapsed(), Some(35));
        caller.reset();
        let mut after = caller.for_label();
        assert_eq!(after.moment(), None);
        assert_eq!(clause(&mut after, 135).elapsed(), Some(5));
        after.reset();
        assert_eq!(clause(&mut clock, 140).elapsed(), Some(10));
    }
}
