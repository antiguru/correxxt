//! The index widths a compiled body commits to, and which of them a body has
//! passed (`docs/design/expressions.md`, "Where Error 5 is raised").
//!
//! Every width is the implementation's: a body that passes one raises
//! `SYNTAX 5` rather than running. Under `cfg(test)` the
//! widths can be lowered for one thread, so a test reaches a width with a
//! small program.

/// A width a body or one of its clauses can pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Width {
    /// The registers live at once: [`Widths::registers`].
    Registers,
    /// What one clause numbers in a `u16` as a call numbers its arguments:
    /// the arguments of one call or send, the items of a `FORWARD ... ARRAY`
    /// with the option parts before them, the registers a `RAISE`'s parts
    /// take together (its `ARRAY` items among them), and the targets of a
    /// `USE ARG` with a default.
    CallArguments,
    /// The entries of one `PARSE` template, which an op counts in a `u16`.
    Template,
    /// The op stream, conditions included: [`Widths::ops`].
    Ops,
    /// The instructions of one body, which an op names in a `u32`.
    Instructions,
    /// The distinct literals of one body: [`Widths::constants`].
    Constants,
    /// The arithmetic ops of one body: [`Widths::arithmetic_sites`].
    ArithmeticSites,
    /// The sends of one body: [`Widths::send_sites`].
    SendSites,
    /// The call ops of one body: [`Widths::call_sites`].
    CallSites,
}

impl Width {
    /// Whether the width bounds one clause rather than the whole body. A
    /// clause past one raises `SYNTAX 5` when it runs; a body past any other
    /// raises it when the body is entered.
    pub(crate) fn bounds_a_clause(self) -> bool {
        match self {
            Width::Registers | Width::CallArguments | Width::Template => true,
            Width::Ops
            | Width::Instructions
            | Width::Constants
            | Width::ArithmeticSites
            | Width::SendSites
            | Width::CallSites => false,
        }
    }
}

/// How many of each counted thing a body may hold.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Widths {
    pub(crate) registers: u16,
    pub(crate) ops: u32,
    pub(crate) constants: u32,
    pub(crate) arithmetic_sites: u32,
    pub(crate) send_sites: u32,
    pub(crate) call_sites: u16,
}

impl Widths {
    /// The widths the op payloads hold. A register or call site index is a
    /// `u16` and `u16::MAX` is never handed out: it is `Op::ARG_OMITTED` for a
    /// register and the uncached call for a site.
    pub(crate) const REAL: Widths = Widths {
        registers: u16::MAX,
        ops: u32::MAX,
        constants: u32::MAX,
        arithmetic_sites: u32::MAX,
        send_sites: u32::MAX,
        call_sites: u16::MAX,
    };

    /// The widths in force on this thread.
    #[cfg(not(test))]
    #[inline(always)]
    pub(crate) fn current() -> Widths {
        Widths::REAL
    }

    /// The widths in force on this thread: [`Widths::REAL`] unless a test
    /// lowered them.
    #[cfg(test)]
    pub(crate) fn current() -> Widths {
        LOWERED.with(std::cell::Cell::get).unwrap_or(Widths::REAL)
    }

    /// Sets the width `key` names (`registers`, `ops`, `constants`,
    /// `arithmetic_sites`, `send_sites` or `call_sites`) to `value`, and
    /// answers whether `key` names one. A value past the field's type panics.
    #[cfg(test)]
    pub(crate) fn set(&mut self, key: &str, value: u64) -> bool {
        fn fits<T: TryFrom<u64>>(key: &str, value: u64) -> T {
            T::try_from(value).unwrap_or_else(|_| panic!("{key}={value} does not fit its width"))
        }
        match key {
            "registers" => self.registers = fits(key, value),
            "ops" => self.ops = fits(key, value),
            "constants" => self.constants = fits(key, value),
            "arithmetic_sites" => self.arithmetic_sites = fits(key, value),
            "send_sites" => self.send_sites = fits(key, value),
            "call_sites" => self.call_sites = fits(key, value),
            _ => return false,
        }
        true
    }

    /// Runs `run` with `self` in force on this thread, and the widths before
    /// it in force again afterwards.
    #[cfg(test)]
    pub(crate) fn lowered<R>(self, run: impl FnOnce() -> R) -> R {
        struct Restore(Option<Widths>);
        impl Drop for Restore {
            fn drop(&mut self) {
                LOWERED.with(|lowered| lowered.set(self.0));
            }
        }
        let _restore = Restore(LOWERED.with(|lowered| lowered.replace(Some(self))));
        run()
    }
}

#[cfg(test)]
std::thread_local! {
    static LOWERED: std::cell::Cell<Option<Widths>> = const { std::cell::Cell::new(None) };
}
