//! The calls a page's script makes on the module built for
//! `wasm32-unknown-unknown`: it writes a program's text where
//! [`rexx_input`] says, calls [`rexx_highlight`] for the number of spans, and
//! reads them at [`rexx_spans`], three `u32`s each: the start and end byte of
//! the span in the text, and its [`crate::Class`].
//!
//! Each export is named with `#[unsafe(no_mangle)]`, the module's only
//! `unsafe`: no `unsafe` block reads or writes memory here, and the script
//! writes the text into a buffer the module owns.
#![allow(unsafe_code)]

use std::cell::RefCell;

thread_local! {
    /// The text [`rexx_input`] made room for.
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    /// The spans of the last [`rexx_highlight`].
    static SPANS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// Makes room for `len` bytes of program text and returns where the script
/// writes them. The address holds until the next call.
#[unsafe(no_mangle)]
pub extern "C" fn rexx_input(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        input.clear();
        input.resize(len, 0);
        input.as_mut_ptr()
    })
}

/// Classes the text at [`rexx_input`] and returns the number of spans, which
/// [`rexx_spans`] holds. A span past `u32::MAX` bytes is left out.
#[unsafe(no_mangle)]
pub extern "C" fn rexx_highlight() -> usize {
    let spans = INPUT.with_borrow(|input| crate::highlight(input));
    SPANS.with_borrow_mut(|out| {
        out.clear();
        for span in spans {
            if let (Ok(start), Ok(end)) = (
                u32::try_from(span.range.start),
                u32::try_from(span.range.end),
            ) {
                out.extend([start, end, span.class.number()]);
            }
        }
        out.len() / 3
    })
}

/// Where the spans of the last [`rexx_highlight`] are, three `u32`s each.
#[unsafe(no_mangle)]
pub extern "C" fn rexx_spans() -> *const u32 {
    SPANS.with_borrow(|spans| spans.as_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The calls in the order a script makes them, the text written through
    /// the input's buffer as the script writes it.
    #[test]
    fn a_script_s_calls_answer_the_spans() {
        let text = b"say 1";
        let _ = rexx_input(text.len());
        INPUT.with_borrow_mut(|input| input.copy_from_slice(text));
        assert_eq!(rexx_highlight(), 2);
        let spans = SPANS.with_borrow(Clone::clone);
        assert_eq!(spans, vec![0, 3, 0, 4, 5, 2]);
        assert_eq!(rexx_spans(), SPANS.with_borrow(|spans| spans.as_ptr()));
    }
}
