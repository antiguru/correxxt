//! The builtin and error message tables, generated from the checked-in
//! interface tables in `data/` and the message texts in `messages/`.
//!
//! # Message texts
//!
//! `messages/<major>.tsv` holds interrexx's own text for each error message
//! of one major, one row per message: `major<TAB>sub<TAB>text`. A text writes
//! insert `k` as `&k` (the utility messages of major 999 too, though the
//! source marks theirs `%k`), and only for a `k` in the row's `rendered` column of
//! `data/errors.tsv`. A line that is empty or starts with `#` is a comment.
//! A text has no tab and no line break. The build checks every file: its
//! name is the major of each of its rows, each code is in `errors.tsv`, no
//! code has two texts, every code has one, and no text uses an insert
//! outside the rendered set. [`errors::MESSAGES`] carries these texts.

pub mod errors {
    include!(concat!(env!("OUT_DIR"), "/errors.rs"));

    /// The text of `message` with its inserts filled in, in position order.
    /// A test that expects a message renders it through this function rather
    /// than quoting the text, so that a change of wording alone fails
    /// nothing.
    pub fn render<const N: usize>(message: Msg<N>, inserts: [&str; N]) -> String {
        let (major, sub) = message.code();
        let text = lookup(major, sub)
            .expect("a message constant names a row")
            .text;
        String::from_utf8(substitute(text, &inserts)).expect("inserts and texts are UTF-8")
    }

    /// `expected` with each `⟨M.S¦v1¦v2⟩` replaced by the text of message
    /// `M.S` with the inserts `v1`, `v2`, ... filled in, and each `⟨M⟩` by the
    /// text of the major `M` on its own. A test writes the message lines it
    /// expects with these markers instead of quoting a wording, so that the
    /// wording can change without the test: the code and the inserts stay in
    /// the expectation.
    pub fn expand(expected: &str) -> String {
        let mut out = String::with_capacity(expected.len());
        let mut rest = expected;
        while let Some(open) = rest.find('⟨') {
            out.push_str(&rest[..open]);
            let after = &rest[open + '⟨'.len_utf8()..];
            let close = after.find('⟩').expect("a ⟨ marker is closed by ⟩");
            let mut parts = after[..close].split('¦');
            let code = parts.next().expect("split yields one part");
            let inserts: Vec<&str> = parts.collect();
            let (major, sub) = match code.split_once('.') {
                Some((major, sub)) => (major, sub),
                None => (code, "0"),
            };
            let message = lookup(
                major.parse().expect("a marker names a major number"),
                sub.parse().expect("a marker names a sub number"),
            )
            .unwrap_or_else(|| panic!("{code} is not a message"));
            let text = String::from_utf8(substitute(message.text, &inserts))
                .expect("inserts and texts are UTF-8");
            out.push_str(&text);
            rest = &after[close + '⟩'.len_utf8()..];
        }
        out.push_str(rest);
        out
    }

    /// `text` with `&1`, `&2`, ... replaced by the values of the same
    /// position. A position with no value stays as written.
    pub fn substitute<V: AsRef<[u8]>>(text: &str, values: &[V]) -> Vec<u8> {
        let Ok(filled) = fill_places(text, |_, index| {
            Ok::<_, std::convert::Infallible>(
                values.get(index).map(|value| value.as_ref().to_vec()),
            )
        });
        filled
    }

    /// `text` with its first `count` places filled (`r[bif.errortext.values.fill]`):
    /// each of them, counted along the text, takes what `value` answers for the
    /// zero-based position its digit names, asked when that place is reached;
    /// every place after those stays as written and `value` is not asked for
    /// it. The first error `value` answers ends the fill.
    pub fn substitute_leading<E>(
        text: &str,
        count: usize,
        mut value: impl FnMut(usize) -> Result<Vec<u8>, E>,
    ) -> Result<Vec<u8>, E> {
        fill_places(text, |occurrence, index| {
            (occurrence < count).then(|| value(index)).transpose()
        })
    }

    /// The places of `text`, an `&` and a digit 1-9, each replaced by what
    /// `fill` answers for its occurrence number and its zero-based position
    /// number, or kept as written for `None`. What was put in is not scanned
    /// again. The first error `fill` answers ends the scan.
    fn fill_places<E>(
        text: &str,
        mut fill: impl FnMut(usize, usize) -> Result<Option<Vec<u8>>, E>,
    ) -> Result<Vec<u8>, E> {
        let mut out = Vec::with_capacity(text.len());
        let mut occurrence = 0;
        let mut bytes = text.as_bytes().iter().copied().peekable();
        while let Some(byte) = bytes.next() {
            if byte != b'&' {
                out.push(byte);
                continue;
            }
            match bytes.peek().copied() {
                Some(digit @ b'1'..=b'9') => {
                    bytes.next();
                    match fill(occurrence, usize::from(digit - b'1'))? {
                        Some(value) => out.extend_from_slice(&value),
                        None => out.extend_from_slice(&[b'&', digit]),
                    }
                    occurrence += 1;
                }
                _ => out.push(b'&'),
            }
        }
        Ok(out)
    }
}

pub mod builtins {
    include!(concat!(env!("OUT_DIR"), "/builtins.rs"));

    /// The builtins excluded, whole or in part, each with its owner and the
    /// reason: the whole exclusions followed by the partial rows.
    pub const EXCLUDED: &[(&str, &str, &str)] = &[];

    /// The owner of `name`'s excluded form and its reason, or `None` for
    /// a name [`EXCLUDED`] does not list.
    pub fn owner_of(name: &str) -> Option<(&'static str, &'static str)> {
        EXCLUDED
            .iter()
            .find(|(excluded, _, _)| *excluded == name)
            .map(|(_, owner, reason)| (*owner, *reason))
    }

    /// Every excluded name, in [`EXCLUDED`] order.
    pub fn excluded_names() -> Vec<&'static str> {
        EXCLUDED.iter().map(|(name, _, _)| *name).collect()
    }

    /// The subset of [`EXCLUDED`] that is excluded only in part, and so is
    /// still in scope in its other form. Named rather than written as a
    /// literal `3` at the two places that subtract it, because "in
    /// `EXCLUDED`" and "excluded outright" are different sets and the
    /// difference is exactly these names.
    pub const PARTIALLY_EXCLUDED: &[&str] = &[];

    /// The builtins excluded outright: [`EXCLUDED`] less
    /// [`PARTIALLY_EXCLUDED`], in `EXCLUDED` order.
    pub fn wholly_excluded() -> Vec<&'static str> {
        EXCLUDED
            .iter()
            .map(|(name, _, _)| *name)
            .filter(|name| !PARTIALLY_EXCLUDED.contains(name))
            .collect()
    }

    /// The names of [`NAMES`] that are builtins only at a language level above
    /// the one this crate implements (`docs/design/decisions.md`, the
    /// language level), each with that level. At this crate's level each is
    /// a routine of the `REXX` package, so a call to one is resolved past the
    /// builtins and the running package's routines, and the name is neither
    /// in scope nor excluded. Empty while this crate implements the level
    /// of the pinned ooRexx.
    pub const LATER_LEVEL: &[(&str, &str)] = &[];

    /// Whether `name` is listed in [`LATER_LEVEL`].
    pub fn is_later_level(name: &str) -> bool {
        LATER_LEVEL.iter().any(|(later, _)| *later == name)
    }

    /// The builtins this crate must be able to run: every name in [`NAMES`] that
    /// is not excluded outright and not of a [later level](LATER_LEVEL), in
    /// `NAMES` order. A partially excluded name is in here, because its
    /// in-scope form still has to work.
    pub fn in_scope() -> Vec<&'static str> {
        let whole = wholly_excluded();
        NAMES
            .iter()
            .copied()
            .filter(|name| !whole.contains(name) && !is_later_level(name))
            .collect()
    }
}
