//! This file stays `mod.rs`, not `support.rs`, because `tests/` is Cargo's
//! integration-test root: a bare `tests/support.rs` would be auto-discovered
//! as its own test binary in addition to being pulled in as a module by the
//! files that declare `mod support;`, compiling these helpers standalone
//! for no reason. Renaming it to `support.rs` would add that extra binary
//! back.

/// The zone every differential comparison reads under unless it asks for
/// another. A `DateTime` answer, including its `hashCode`, is computed from
/// the instant and the zone, so a comparison that left the zone to the
/// developer's machine would agree in UTC and nowhere else.
pub const PINNED_ZONE: &str = "UTC";

/// The process's environment with `TZ` set to [`PINNED_ZONE`], for the crate
/// side of a comparison. Entries named in `overrides` replace the inherited
/// ones, `TZ` included, matching what `Oracle::run_in` does to the spawned
/// oracle.
pub fn zone_pinned_environment(overrides: &[(String, String)]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut environment: Vec<(Vec<u8>, Vec<u8>)> = std::env::vars_os()
        .filter(|(name, _)| {
            name != "TZ" && !overrides.iter().any(|(over, _)| over.as_str() == name)
        })
        .map(|(name, value)| {
            use std::os::unix::ffi::OsStringExt as _;
            (name.into_vec(), value.into_vec())
        })
        .collect();
    if !overrides.iter().any(|(name, _)| name == "TZ") {
        environment.push((b"TZ".to_vec(), PINNED_ZONE.as_bytes().to_vec()));
    }
    environment.extend(
        overrides
            .iter()
            .map(|(name, value)| (name.clone().into_bytes(), value.clone().into_bytes())),
    );
    environment
}

/// The arity probe both `collection_arity.rs` and `introspection_arity.rs`
/// drive: one machine, two tables, parameterised by the four files each
/// reads and writes. Its own module doc carries the verdicts and the rule
/// that a list is only real if the oracle completes the send.
pub mod arity;

/// Which methods of the built-in classes are written in Rust, and how many arguments one takes, for
/// `collection_scopes.rs` and `introspection_scopes.rs`.
pub mod native_table;

/// Running a program through the oracle and comparing the three
/// observable channels. Its own module doc carries the memory limit, the
/// missing-binary rule and why an invocation count is kept there. Shared for
/// the same reason [`normalize_stderr`] is: every differential harness has
/// to invoke the oracle identically or their results are not comparable.
pub mod oracle;

/// A run under a memory bound: an address-space cap where the host enforces
/// one, a measured peak resident set where it does not.
pub mod memory_cap;

/// Drops the message text of an error report from output, for comparisons with the
/// oracle that must not depend on wording.
pub mod error_text;

/// The Deviations table, `corpus/deviations.tsv`, and the chapter
/// headings it is held equal to.
pub mod deviations;

/// The oracle's private `XDG_RUNTIME_DIR`, whose daemon is stopped when the process, or under
/// nextest the run, ends.
pub mod oracle_runtime;

/// The descendants of a process, read from `ps`.
pub mod process_tree;

/// What a corpus program runs with besides its own text, read and laid out the
/// same way by every harness that runs corpus programs.
pub mod sidecar;

/// What the differential tests that run one `rexx` process per case share: the scratch
/// directory, the private service, the command for either side.
pub mod rexx_service;

/// The private API service of one run, under the temporary directory, never the target
/// directory, because the platform bounds its socket path.
pub mod api_socket;

/// The check on a run started through `bounded-run`: one stopped at its bound fails.
pub mod bounded;

/// The oracle's trace prefix table, all nineteen -- not only the subset this
/// crate has an emitter for. See the module doc for why the markers nothing
/// here has ever produced are carried anyway: the alternative is a list that
/// has to be remembered and extended each time a change adds an emitter,
/// which is exactly the kind of silent-drift risk this project keeps finding
/// in its own harnesses. `tests/trace_oracle.rs`'s
/// `every_trace_prefix_is_witnessed_or_carries_an_owner` asserts its own
/// `PREFIX_COVERAGE` equals this list, so the two cannot drift and neither
/// can be shortened quietly.
pub const TRACE_PREFIXES: &[[u8; 3]] = &[
    *b"*-*", // TRACE_PREFIX_CLAUSE
    *b"+++", // TRACE_PREFIX_ERROR
    *b">>>", // TRACE_PREFIX_RESULT
    *b">.>", // TRACE_PREFIX_DUMMY
    *b">V>", // TRACE_PREFIX_VARIABLE
    *b">E>", // TRACE_PREFIX_DOTVARIABLE
    *b">L>", // TRACE_PREFIX_LITERAL
    *b">F>", // TRACE_PREFIX_FUNCTION
    *b">P>", // TRACE_PREFIX_PREFIX
    *b">O>", // TRACE_PREFIX_OPERATOR
    *b">C>", // TRACE_PREFIX_COMPOUND
    *b">M>", // TRACE_PREFIX_MESSAGE
    *b">A>", // TRACE_PREFIX_ARGUMENT
    *b">=>", // TRACE_PREFIX_ASSIGNMENT
    *b">I>", // TRACE_PREFIX_INVOCATION
    *b">N>", // TRACE_PREFIX_NAMESPACE
    *b">K>", // TRACE_PREFIX_KEYWORD
    *b">R>", // TRACE_PREFIX_ALIAS
    *b"<I<", // TRACE_PREFIX_INVOCATION_EXIT
];

/// Byte offset of the 3-byte prefix marker, identical on every trace line
/// regardless of shape: `correxxt/src/trace/format.rs`'s `push_clause` puts
/// `*-*` at 7 (`{line:>6} ` is 7 bytes), and its `push_prefixed_blanks`
/// puts a value line's own prefix at 7 too (7 blanks standing in for the
/// unused line-number field). Re-derived here rather than imported: this
/// crate's constant is `pub(crate)`, invisible to an integration test,
/// which compiles as a separate crate linking against the library only
/// through its public surface.
const PREFIX_OFFSET: usize = 7;
const PREFIX_LENGTH: usize = 3;

/// Collapses the run of ASCII space bytes between a trace line's prefix
/// marker and its content down to one canonical space, in every line of
/// `stderr` that has a known marker at [`PREFIX_OFFSET`] and is not
/// itself the raw continuation of a value opened on an earlier physical
/// line. See the module doc for the full scope statement, including the
/// "a traced value can itself contain a raw newline" paragraph this
/// continuation tracking exists for.
pub fn normalize_stderr(bytes: &[u8]) -> Vec<u8> {
    let bytes = normalize_library_lines(bytes);
    let bytes = bytes.as_slice();
    let had_trailing_newline = bytes.last() == Some(&b'\n');
    let mut lines: Vec<&[u8]> = bytes.split(|&b| b == b'\n').collect();
    if had_trailing_newline {
        // A trailing `\n` makes `split` yield one final empty slice; drop
        // it so the rejoin below does not invent a second trailing `\n`.
        lines.pop();
    }

    let mut out = Vec::with_capacity(bytes.len());
    // True while a genuine trace line opened a `"` (`push_quoted`/
    // `push_quoted_tag`) that its own physical line did not close --
    // every line read in that state is a raw continuation of that
    // value's own bytes, not a fresh record, so it is copied through
    // untouched and cannot itself open or close anything. See the module
    // doc for why only a *recognised* trace line, never an arbitrary
    // line, is allowed to arm this.
    let mut inside_open_quote = false;
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push(b'\n');
        }
        if inside_open_quote {
            out.extend_from_slice(line);
            if has_odd_quote_count(line) {
                inside_open_quote = false;
            }
        } else {
            out.extend_from_slice(&normalize_line(line));
            if is_trace_line(line) && has_odd_quote_count(line) {
                inside_open_quote = true;
            }
        }
    }
    if had_trailing_newline {
        out.push(b'\n');
    }
    out
}

/// What replaces the number of a library level's traceback line: the field's
/// six columns, the number right-aligned. `r[cond.information.library]` leaves
/// the number, and how many such levels there are, unspecified.
const LIBRARY_LINE_FIELD: &[u8] = b"     N";

/// What replaces the text of a library level's traceback line. The text says
/// that the code has no source, and its wording and the names in it are not
/// specified (`r[cond.information.library.trace]`).
const LIBRARY_LINE_TEXT: &[u8] = b"<no source>";

/// The package of the class library, `REXX` (`r[cond.information.library]`),
/// as the traceback line of one of its levels names it: the last string in
/// double quotes in the line's text. Whether a numbered traceback line is a
/// library level's is told by it, since the rest of such a line's text is not
/// specified.
const LIBRARY_PACKAGE: &[u8] = b"\"REXX\"";

/// The tail of an error report's first line when the error was raised in the
/// class library, up to the number.
const LIBRARY_REPORT_MARK: &[u8] = b" running REXX line ";

/// `r[cond.information.library]` as a comparison: a line number in the class
/// library, the indentation of its trace line, and the number of library
/// levels, are not observable. Every traceback line of a library method (a
/// numbered `*-*` line whose text names the package [`LIBRARY_PACKAGE`] as its
/// last quoted string) has its number replaced
/// by a placeholder of the same width, the blanks after `*-*` replaced by one
/// and its text replaced by a placeholder, since the wording and the names in
/// it are not specified. A run of adjacent such lines is kept as its last line
/// (the level nearest the code that sent the message), and the report's
/// `running REXX line <n>` is `running REXX line N`. The lineless
/// `running REXX` form, a user line, the level of a user package without
/// source, and every other byte are unchanged. A clause of Rexx code whose last
/// string is `"REXX"` would be read as a library level.
pub fn normalize_library_lines(bytes: &[u8]) -> Vec<u8> {
    let had_trailing_newline = bytes.last() == Some(&b'\n');
    let mut lines: Vec<&[u8]> = bytes.split(|&b| b == b'\n').collect();
    if had_trailing_newline {
        lines.pop();
    }
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(lines.len());
    let mut previous_was_library_frame = false;
    for line in lines {
        if let Some(frame) = library_frame(line) {
            if previous_was_library_frame {
                out.pop();
            }
            out.push(frame);
            previous_was_library_frame = true;
        } else {
            out.push(library_report(line));
            previous_was_library_frame = false;
        }
    }
    let mut joined = out.join(&b'\n');
    if had_trailing_newline {
        joined.push(b'\n');
    }
    joined
}

/// `line` with its number and text replaced, when it is a traceback line of a
/// library method: blanks, digits, ` *-* ` and a text whose last quoted
/// string is [`LIBRARY_PACKAGE`].
fn library_frame(line: &[u8]) -> Option<Vec<u8>> {
    let blanks = line.iter().take_while(|&&b| b == b' ').count();
    let digits = line[blanks..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let rest = &line[blanks + digits..];
    if digits == 0 || !rest.starts_with(b" *-* ") {
        return None;
    }
    let text = &rest[b" *-* ".len()..];
    if last_quoted(text) != Some(LIBRARY_PACKAGE) {
        return None;
    }
    // The blanks after `*-*` are the nesting depth of the clause that was
    // running, which `r[cond.information.library]` leaves unspecified for a
    // library level.
    let mut out = Vec::with_capacity(line.len());
    out.extend_from_slice(LIBRARY_LINE_FIELD);
    out.extend_from_slice(b" *-* ");
    out.extend_from_slice(LIBRARY_LINE_TEXT);
    Some(out)
}

/// The last string in double quotes in `text`, quotes included.
fn last_quoted(text: &[u8]) -> Option<&[u8]> {
    let close = text.iter().rposition(|&b| b == b'"')?;
    let open = text[..close].iter().rposition(|&b| b == b'"')?;
    Some(&text[open..=close])
}

/// `line` with the number of `Error n running REXX line <n>:` replaced, when
/// it is that line.
fn library_report(line: &[u8]) -> Vec<u8> {
    let Some(at) = line
        .windows(LIBRARY_REPORT_MARK.len())
        .position(|w| w == LIBRARY_REPORT_MARK)
    else {
        return line.to_vec();
    };
    if !line.starts_with(b"Error ") {
        return line.to_vec();
    }
    let number_at = at + LIBRARY_REPORT_MARK.len();
    let digits = line[number_at..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits == 0 || line.get(number_at + digits) != Some(&b':') {
        return line.to_vec();
    }
    let mut out = line[..number_at].to_vec();
    out.push(b'N');
    out.extend_from_slice(&line[number_at + digits..]);
    out
}

/// Whether `line` has a recognised prefix marker at
/// `PREFIX_OFFSET..PREFIX_OFFSET + PREFIX_LENGTH` -- shared between
/// [`normalize_line`] (what to do with such a line) and
/// [`normalize_stderr`] (whether such a line's own quote parity may arm
/// the continuation tracking there).
fn is_trace_line(line: &[u8]) -> bool {
    let marker_end = PREFIX_OFFSET + PREFIX_LENGTH;
    line.len() >= marker_end
        && TRACE_PREFIXES
            .iter()
            .any(|known| known.as_slice() == &line[PREFIX_OFFSET..marker_end])
}

/// Whether `line` contains an odd number of `"` bytes. `push_quoted`/
/// `push_quoted_tag` (`trace/format.rs`) always emit `"` in a pair -- open, then
/// close -- so a physical line carrying only one of the pair is exactly
/// the signal that the value it belongs to continues onto the next
/// physical line.
fn has_odd_quote_count(line: &[u8]) -> bool {
    error_text::has_odd_quotes(line)
}

/// One line of [`normalize_stderr`], for a line already known not to be a
/// continuation. Returns `line` untouched unless [`is_trace_line`], in
/// which case the run of spaces immediately after the marker -- and
/// *only* that first run, stopping at the first non-space byte -- is
/// collapsed to exactly one space.
fn normalize_line(line: &[u8]) -> Vec<u8> {
    if !is_trace_line(line) {
        return line.to_vec();
    }
    let marker_end = PREFIX_OFFSET + PREFIX_LENGTH;

    let after_marker = &line[marker_end..];
    let space_run = after_marker.iter().take_while(|&&b| b == b' ').count();
    let content = &after_marker[space_run..];

    let mut out = Vec::with_capacity(line.len());
    out.extend_from_slice(&line[..marker_end]);
    // Every formatter in `trace/format.rs` guarantees at least one space here
    // (the fixed template byte on a clause line, or the fixed `3 +
    // indent` run on a value line), so `space_run` is never really 0 in
    // practice; guarded anyway so a malformed or truncated line never
    // grows a space that was not there.
    if space_run > 0 {
        out.push(b' ');
    }
    out.extend_from_slice(content);
    out
}

#[cfg(test)]
mod tests {
    use super::normalize_stderr;

    /// The shape DEVIATION 0 exists for: the same clause, at the same
    /// line number, with two different indent widths (0 and 2 -- exactly
    /// the oracle-counter-defect delta the exclusions file measures). This
    /// is the positive case: normalisation must make these equal, or the
    /// whole deviation buys nothing.
    #[test]
    fn two_clause_lines_differing_only_in_indent_width_normalise_equal() {
        let indent_0 = b"     4 *-* say 1/0\n";
        let indent_2 = b"     4 *-*   say 1/0\n";
        assert_ne!(
            indent_0.as_slice(),
            indent_2.as_slice(),
            "sanity: byte-exact still differs"
        );
        assert_eq!(normalize_stderr(indent_0), normalize_stderr(indent_2));
    }

    /// The same shape for a value line's own indent-driven gap
    /// (`push_prefixed_blanks`'s `3 + indent`), independent of the clause
    /// case above: indent 0 (3 spaces after the marker) versus indent 2
    /// (5 spaces), same prefix, same quoted content.
    #[test]
    fn two_value_lines_differing_only_in_indent_width_normalise_equal() {
        let indent_0 = b"       >>>   \"2\"\n";
        let indent_2 = b"       >>>     \"2\"\n";
        assert_ne!(
            indent_0.as_slice(),
            indent_2.as_slice(),
            "sanity: byte-exact still differs"
        );
        assert_eq!(normalize_stderr(indent_0), normalize_stderr(indent_2));
    }

    /// A line with no known marker at [`PREFIX_OFFSET`] -- ordinary
    /// program output, or an `error.rs::report` banner line -- is
    /// returned byte-for-byte, runs of spaces and all: this is what
    /// proves the normalisation cannot reach outside trace lines.
    #[test]
    fn a_non_trace_line_is_untouched_including_its_own_spaces() {
        let banner = b"Error 42 running /tmp/x.rex line 8:  Interpretation error\n";
        assert_eq!(normalize_stderr(banner), banner.to_vec());

        let padded_say = b"a    b\n"; // arbitrary program output, not a trace line
        assert_eq!(normalize_stderr(padded_say), padded_say.to_vec());
    }

    /// Base two-line transcript every negative control below mutates:
    /// a clause echo (indent 1, simulating one flavour of the counter
    /// defect) followed by its own `>>>` value line (indent 0) -- two
    /// different indent widths in the same transcript, so a control that
    /// still differs after normalisation is not merely showing that
    /// indent normalisation is a no-op here.
    fn base_transcript() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"     2 *-*  x = 1 + 1\n");
        out.extend_from_slice(b"       >>>   \"2\"\n");
        out
    }

    /// Negative control 1: a missing line. Deleting the value line
    /// entirely is a **content** divergence (a line's presence), not an
    /// indent one, and normalisation must not paper over it.
    #[test]
    fn a_missing_line_still_differs_after_normalisation() {
        let base = base_transcript();
        let mut missing_line = Vec::new();
        missing_line.extend_from_slice(b"     2 *-*    x = 1 + 1\n"); // wider indent
        // (no second line at all)
        assert_ne!(
            normalize_stderr(&base),
            normalize_stderr(&missing_line),
            "a dropped line must not normalise away"
        );
    }

    /// Negative control 2: the same two lines, reordered. Line **order**
    /// is required to stay byte-exact, and normalisation operates per
    /// line, so swapping them must still be caught.
    #[test]
    fn a_reordered_line_still_differs_after_normalisation() {
        let base = base_transcript();
        let mut reordered = Vec::new();
        reordered.extend_from_slice(b"       >>>     \"2\"\n"); // wider indent
        reordered.extend_from_slice(b"     2 *-* x = 1 + 1\n");
        assert_ne!(
            normalize_stderr(&base),
            normalize_stderr(&reordered),
            "a reordered pair of lines must not normalise away"
        );
    }

    /// Negative control 3: the value itself changed (`"2"` to `"3"`).
    /// Value-line **content** is exactly what DEVIATION 0's own "why"
    /// paragraph carves out as never touched, since nothing else in the
    /// output exposes an intermediate result or evaluation order.
    #[test]
    fn a_changed_value_still_differs_after_normalisation() {
        let base = base_transcript();
        let mut changed_value = Vec::new();
        changed_value.extend_from_slice(b"     2 *-*    x = 1 + 1\n"); // wider indent
        changed_value.extend_from_slice(b"       >>>     \"3\"\n"); // wider indent, changed value
        assert_ne!(
            normalize_stderr(&base),
            normalize_stderr(&changed_value),
            "a changed value must not normalise away"
        );
    }

    /// Negative control 4 -- the review-round-1 finding (I1). Real oracle
    /// stderr, captured (not hand-written) from `trace i` /
    /// `x = '0a'x || "       >>>   z"` (`'0a'x` is one raw byte, 0x0A):
    /// the value's own embedded newline splits its `>O>`/`>>>`/`>=>`
    /// records' quoted content across two physical lines each, and the
    /// tail of each -- `       >>>   z"` -- lines up with `PREFIX_OFFSET`
    /// exactly like a fresh `>>>` record purely by chance.
    #[test]
    fn a_traced_values_own_embedded_newline_does_not_let_its_continuation_absorb_a_content_change()
    {
        let correct: &[u8] = b"     2 *-* x = '0a'x || \"       >>>   z\"\n       >L>   \"\n\"\n       >L>   \"       >>>   z\"\n       >O>   \"||\" => \"\n       >>>   z\"\n       >>>   \"\n       >>>   z\"\n       >=>   X <= \"\n       >>>   z\"\n";
        let mutated: &[u8] = b"     2 *-* x = '0a'x || \"       >>>   z\"\n       >L>   \"\n\"\n       >L>   \"       >>>   z\"\n       >O>   \"||\" => \"\n       >>>  z\"\n       >>>   \"\n       >>>   z\"\n       >=>   X <= \"\n       >>>   z\"\n";
        assert_ne!(correct, mutated, "sanity: byte-exact still differs");
        assert_ne!(
            normalize_stderr(correct),
            normalize_stderr(mutated),
            "a content change inside a value's own embedded-newline \
             continuation must not normalise away"
        );
    }

    use super::normalize_library_lines;

    /// The traceback line of a library method at line `number`.
    fn frame(number: &str) -> Vec<u8> {
        format!(
            "{number:>6} *-* {}\n",
            correxxt_inventory::errors::expand("⟨101.24¦UNKNOWN¦Monitor¦REXX⟩")
        )
        .into_bytes()
    }

    fn transcript(frame: &[u8], report_line: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(frame);
        out.extend_from_slice(b"     2 *-* x = .Validate~number('N', 'x')\n");
        out.extend_from_slice(
            format!("Error 88 running REXX line {report_line}:  Invented major text.\n").as_bytes(),
        );
        out
    }

    /// The same library frame at another line, and the report naming it,
    /// compare equal: the number is unspecified.
    #[test]
    fn a_different_library_line_normalises_equal() {
        let one = transcript(&frame("1459"), "1459");
        let other = transcript(&frame("88"), "88");
        assert_ne!(one, other, "sanity: byte-exact still differs");
        assert_eq!(normalize_stderr(&one), normalize_stderr(&other));
        assert_eq!(
            normalize_library_lines(&one),
            normalize_library_lines(&other)
        );
    }

    /// The same library frame at another nesting depth compares equal: the
    /// indentation of a library level's trace line is unspecified.
    #[test]
    fn a_different_library_indentation_normalises_equal() {
        let text = correxxt_inventory::errors::expand("⟨101.24¦UNKNOWN¦Monitor¦REXX⟩");
        let shallow = format!("  1459 *-*     {text}\n");
        let deep = format!("  1459 *-*         {text}\n");
        let (shallow, deep) = (shallow.as_bytes(), deep.as_bytes());
        assert_ne!(
            shallow.to_vec(),
            deep.to_vec(),
            "sanity: byte-exact still differs"
        );
        assert_eq!(
            normalize_library_lines(shallow),
            normalize_library_lines(deep)
        );
        assert_eq!(normalize_stderr(shallow), normalize_stderr(deep));
        let user = b"     5 *-*     say 1\n";
        assert_ne!(
            normalize_library_lines(user),
            normalize_library_lines(b"     5 *-* say 1\n"),
            "a user line keeps its indentation"
        );
    }

    /// An extra library level, with a method of another name, between the
    /// sender and the raiser compares equal: the number of levels is
    /// unspecified.
    #[test]
    fn an_extra_library_frame_normalises_equal() {
        let one = transcript(&frame("1459"), "1459");
        let mut two = Vec::new();
        two.extend_from_slice(
            format!(
                "    12 *-* {}\n",
                correxxt_inventory::errors::expand("⟨101.24¦HELPER¦Validate¦REXX⟩")
            )
            .as_bytes(),
        );
        two.extend_from_slice(&transcript(&frame("88"), "12"));
        assert_ne!(one, two, "sanity: byte-exact still differs");
        assert_eq!(normalize_stderr(&one), normalize_stderr(&two));
    }

    /// A user line that differs only in its number is still a difference.
    #[test]
    fn a_different_user_line_still_differs() {
        let one = transcript(&frame("1459"), "1459");
        let mut other = one.clone();
        let at = other.windows(7).position(|w| w == b"     2 ").unwrap();
        other[at + 5] = b'3';
        assert_ne!(normalize_stderr(&one), normalize_stderr(&other));
    }

    /// A level is a library level by its package: the level of a user package
    /// without source keeps its number and stays a level of its own, and so
    /// does a user clause whose text holds the words of a library level's.
    #[test]
    fn a_library_frame_is_told_by_its_package_and_a_user_line_is_not() {
        let one = transcript(&frame("1459"), "1459");
        // The names in a library level's text are not specified.
        let renamed = format!(
            "    77 *-* {}\n",
            correxxt_inventory::errors::expand("⟨101.24¦OTHER¦Validate¦REXX⟩")
        );
        let renamed = transcript(renamed.as_bytes(), "1459");
        assert_eq!(normalize_stderr(&one), normalize_stderr(&renamed));
        let user_package = format!(
            "    77 *-* {}\n",
            correxxt_inventory::errors::expand("⟨101.24¦UNKNOWN¦Monitor¦/tmp/x.rex⟩")
        );
        let two = transcript(user_package.as_bytes(), "1459");
        assert_ne!(normalize_stderr(&one), normalize_stderr(&two));
        // A user level without source, at another line, or twice where the
        // other side has it once.
        let routine = |number: &str| {
            format!(
                "{number:>6} *-* {}\n",
                correxxt_inventory::errors::expand("⟨101.25¦R¦/t/x.rxo⟩")
            )
        };
        let at_3 = routine("3");
        let at_7 = routine("7");
        assert_ne!(
            normalize_library_lines(at_3.as_bytes()),
            normalize_library_lines(at_7.as_bytes())
        );
        let twice = format!("{at_3}{at_3}");
        assert_ne!(
            normalize_library_lines(twice.as_bytes()),
            normalize_library_lines(at_3.as_bytes())
        );
        // A user clause that holds the words of a library level's text.
        let clause = b"    12 *-* say 'no source' 1/0\n";
        let clause_13 = b"    13 *-* say 'no source' 1/0\n";
        assert_ne!(normalize_stderr(clause), normalize_stderr(clause_13));
        let user = b"    12 *-* say 'one'\n";
        let user_other = b"    12 *-* say 'other'\n";
        assert_ne!(normalize_stderr(user), normalize_stderr(user_other));
    }

    /// The report of an error in a program, and the lineless library report,
    /// are not touched.
    #[test]
    fn a_program_report_and_the_lineless_report_are_untouched() {
        let program = b"Error 42 running /tmp/x.rex line 8:  Arithmetic overflow\n";
        assert_eq!(normalize_library_lines(program), program.to_vec());
        let lineless = b"Error 98 running REXX:  Something\n";
        assert_eq!(normalize_library_lines(lineless), lineless.to_vec());
    }

    /// Output that is no traceback at all, trailing newline or none, is
    /// returned as it was.
    #[test]
    fn other_bytes_are_untouched() {
        for text in [&b"a  b\n"[..], b"a  b", b"", b"\n\n"] {
            assert_eq!(normalize_library_lines(text), text.to_vec());
        }
    }
}
