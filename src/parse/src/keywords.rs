//! The keywords of the language, with the ids that they have in every table over
//! [`table`].
//!
//! The constants may stand in a pattern:
//!
//! ```
//! use correxxt_parse::{ProgramSource, SourceKind, Tokens, keywords};
//!
//! let source = ProgramSource::new(b"say 'a'".to_vec(), SourceKind::Program);
//! let tokens = Tokens::scan(&source, &mut keywords::symbols());
//! let instruction = match tokens.tokens()[0].symbol() {
//!     Some(keywords::SAY) => "SAY",
//!     _ => "another one",
//! };
//! assert_eq!(instruction, "SAY");
//! ```
//!
//! They mean nothing in a table that is not over [`table`].

use correxxt_forks::OnceLock;

use crate::symbols::{SymbolId, SymbolTable};

/// Declares a constant for every word, and `WORDS` with all of them in order.
macro_rules! keywords {
    ($($word:ident)*) => {
        /// The keywords. The id of each is its place here.
        const WORDS: &[&str] = &[$(stringify!($word)),*];

        $(
            #[doc = concat!("The id of `", stringify!($word), "`.")]
            pub const $word: SymbolId = id(stringify!($word));
        )*
    };
}

keywords! {
    ABSTRACT ADDITIONAL ADDRESS ALL ANNOTATE ANY APPEND ARG ARGUMENTS ARRAY ATTRIBUTE BY
    CALL CASE CASELESS CATCH CLASS CONDITION CONSTANT CONTINUE COUNTER DELEGATE
    DESCRIPTION DIGITS DO DROP ELSE END ENGINEERING ERROR EXIT EXPERIMENTAL EXPOSE
    EXTERNAL FAILURE FALSE FINALLY FOR FOREVER FORM FORWARD FUZZ GET GUARD GUARDED HALT
    IF INDEX INHERIT INPUT INTERPRET ITEM ITERATE LABEL LEAVE LIBRARY LINEIN LOCAL LOOP
    LOSTDIGITS LOWER MESSAGE METACLASS METHOD MIXINCLASS NAME NAMESPACE NOINHERIT
    NOMETHOD NOP NOPROLOG NORMAL NOSTRING NOTREADY NOVALUE NUMERIC OFF ON OPTIONS
    OTHERWISE OUTPUT OVER PACKAGE PARSE PRIVATE PROCEDURE PROLOG PROPAGATE PROTECTED
    PUBLIC PULL PUSH QUEUE RAISE REPLACE REPLY REQUIRES RESOURCE RETURN ROUTINE SAY
    SCIENTIFIC SELECT SET SIGNAL SOURCE STEM STREAM STRICT SUBCLASS SYNTAX THEN THROW TO
    TRACE TRUE UNGUARDED UNPROTECTED UNTIL UPPER USE USER USING VALUE VAR VERSION WHEN
    WHILE WITH
}

/// The id of `word`, one of [`WORDS`].
const fn id(word: &str) -> SymbolId {
    let mut place = 0;
    let mut id = 0;
    while !is_same(WORDS[place], word) {
        place += 1;
        id += 1;
    }
    SymbolId::of_keyword(id)
}

/// `a == b`, for a constant.
const fn is_same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut at = 0;
    while at < a.len() && at < b.len() && a[at] == b[at] {
        at += 1;
    }
    at == a.len() && at == b.len()
}

/// The table that holds the keywords and nothing else, for [`SymbolTable::over`]. It is
/// the same one at every call.
pub fn table() -> &'static SymbolTable {
    static TABLE: OnceLock<SymbolTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = SymbolTable::default();
        for word in WORDS {
            table.intern(word);
        }
        table
    })
}

/// A new table over [`table`], to read a text with.
pub fn symbols() -> SymbolTable {
    SymbolTable::over(table())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_constant_names_its_word() {
        let symbols = symbols();
        assert_eq!(symbols.len(), WORDS.len());
        assert_eq!(symbols.base_len(), WORDS.len());
        for word in WORDS {
            assert_eq!(symbols.name(id(word)), *word);
        }
        assert_eq!(symbols.name(ABSTRACT), "ABSTRACT");
        assert_eq!(symbols.name(SAY), "SAY");
        assert_eq!(symbols.name(WITH), "WITH");
    }

    #[test]
    fn a_table_over_the_keywords_finds_them_in_any_case() {
        let mut symbols = symbols();
        assert_eq!(symbols.intern("Otherwise"), OTHERWISE);
        assert_eq!(symbols.intern("other").index(), WORDS.len());
    }
}
