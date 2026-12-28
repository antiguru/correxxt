//! Retained program source and physical line lookup (`SOURCELINE`).

use std::borrow::Cow;
use std::ops::Range;

use crate::feature::Features;

/// Where a `ProgramSource`'s text came from, which decides how it is divided
/// into lines.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum SourceKind {
    /// A whole program, from a file or a buffer.
    Program,
    /// The string that an INTERPRET runs: always one line, whatever it holds
    /// (lex.characters.interpret).
    Interpret,
    /// Source given as an array of lines, which no byte in them divides further.
    Lines,
}

/// What [`ProgramSource::parts`] shows of a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceParts<'s> {
    pub(crate) text: &'s [u8],
    /// The range of each line in `text`, without its line end.
    pub(crate) lines: &'s [(usize, usize)],
    pub(crate) kind: SourceKind,
    /// The line that an `Interpret` source is numbered with.
    pub(crate) interpret_line: usize,
    pub(crate) traceable: bool,
    pub(crate) image_name: Option<&'s [u8]>,
}

/// The retained text of one Rexx program, indexed by physical line. Two that
/// are equal are read alike.
#[derive(PartialEq, Eq)]
pub struct ProgramSource {
    /// The text. For a `Program` it ends before the first byte `'1A'x`, if there is
    /// one (lex.characters.eof).
    text: Vec<u8>,
    /// Byte range of each physical line's content, in order, with any line
    /// terminator excluded. Index 0 holds line 1 (`SOURCELINE` is 1-based).
    /// Starts are strictly increasing, which is what makes `line_of`'s
    /// binary search valid.
    lines: Vec<(usize, usize)>,
    kind: SourceKind,
    /// For an `Interpret` source, the line of the clause that runs it, which error
    /// messages name for every line of the string.
    interpret_line: usize,
    /// Whether a program may show this text. A program restored from a compiled
    /// image is parsed from the source the image holds and shows none of it: no
    /// lines, no trace, and a traceback line naming the program in place of the
    /// clause.
    traceable: bool,
    /// The name the image gives the routine it holds, for a restored source.
    image_name: Option<Box<[u8]>>,
    /// The features the caller enables for this text, beyond those its own
    /// `::OPTIONS` directives name: what an `INTERPRET` string, which has no
    /// directives, is read with.
    features: Features,
}

impl std::hash::Hash for ProgramSource {
    /// Of the text alone, which tells almost any two apart.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.text.hash(state);
    }
}

impl ProgramSource {
    /// The source `text`, with its lines as lex.characters.line-end,
    /// lex.characters.eof and lex.characters.interpret divide it. An empty program
    /// has no lines, and an empty `Interpret` text has one. A text of the kind `Lines` is
    /// divided as a `Program` is: [`from_lines`](Self::from_lines) takes lines that are
    /// given, and divides none of them. Its other fields are
    /// those of [`from_lines`](Self::from_lines), but for `kind`.
    pub fn new(text: Vec<u8>, kind: SourceKind) -> Self {
        let mut text = text;
        let lines = match kind {
            SourceKind::Interpret => vec![(0, text.len())],
            SourceKind::Program | SourceKind::Lines => {
                if let Some(end) = text.iter().position(|&byte| byte == 0x1A) {
                    text.truncate(end);
                }
                line_index(&text)
            }
        };
        ProgramSource {
            text,
            lines,
            kind,
            interpret_line: 1,
            traceable: true,
            image_name: None,
            features: Features::default(),
        }
    }

    /// The source a compiled image holds: a [`SourceKind::Program`] that is
    /// not [traceable](ProgramSource::is_traceable), with the name the image
    /// gives its routine.
    pub fn compiled(text: Vec<u8>, name: Box<[u8]>) -> Self {
        let mut source = ProgramSource::new(text, SourceKind::Program);
        source.traceable = false;
        source.image_name = Some(name);
        source
    }

    /// The size of the text in bytes.
    pub fn size(&self) -> usize {
        self.text.len()
    }

    /// Every field but the features.
    pub(crate) fn parts(&self) -> SourceParts<'_> {
        SourceParts {
            text: &self.text,
            lines: &self.lines,
            kind: self.kind,
            interpret_line: self.interpret_line,
            traceable: self.traceable,
            image_name: self.image_name.as_deref(),
        }
    }

    /// A source from what [`Self::parts`] answered for one.
    pub(crate) fn from_parts(
        text: Vec<u8>,
        lines: Vec<(usize, usize)>,
        kind: SourceKind,
        interpret_line: usize,
        traceable: bool,
        image_name: Option<Box<[u8]>>,
    ) -> Self {
        ProgramSource {
            text,
            lines,
            kind,
            interpret_line,
            traceable,
            image_name,
            features: Features::default(),
        }
    }

    /// This source with `features` enabled for it, in addition to any its own
    /// directives name.
    #[must_use]
    pub fn with_features(mut self, features: Features) -> Self {
        self.features = features;
        self
    }

    /// The features the caller enabled for this source.
    pub fn features(&self) -> Features {
        self.features
    }

    /// The name a compiled image gives the routine it holds, or `None` for a
    /// source that is no image's.
    pub fn image_name(&self) -> Option<&[u8]> {
        self.image_name.as_deref()
    }

    /// A [`SourceKind::Lines`] source: the line index is given rather than
    /// scanned, so nothing inside an element can divide it.
    pub fn from_lines(lines: &[&[u8]]) -> Self {
        let mut text = Vec::new();
        let mut index = Vec::with_capacity(lines.len());
        for (position, line) in lines.iter().enumerate() {
            // Between elements and never before the first, which is what
            // keeps every line's start strictly greater than the one before
            // it -- `line_of`'s binary search rests on that, and two empty
            // elements in a row would otherwise share a start.
            if position > 0 {
                text.push(b'\n');
            }
            let start = text.len();
            text.extend_from_slice(line);
            index.push((start, text.len()));
        }
        ProgramSource {
            text,
            lines: index,
            kind: SourceKind::Lines,
            interpret_line: 1,
            traceable: true,
            image_name: None,
            features: Features::default(),
        }
    }

    /// The string an `INTERPRET` on line `line` is about to run.
    pub fn interpret(text: Vec<u8>, line: usize) -> Self {
        let mut source = ProgramSource::new(text, SourceKind::Interpret);
        source.interpret_line = line;
        source
    }

    /// The line an error message's insert names for physical line `line`:
    /// `line` itself, or for an `INTERPRET` string the line of the clause
    /// running it.
    pub fn message_line(&self, line: usize) -> usize {
        match self.kind {
            SourceKind::Interpret => self.interpret_line,
            SourceKind::Program | SourceKind::Lines => line,
        }
    }

    /// What this source holds.
    pub fn kind(&self) -> SourceKind {
        self.kind
    }

    /// Whether a program may show this text: false for the source a
    /// compiled image holds ([`ProgramSource::compiled`]).
    pub fn is_traceable(&self) -> bool {
        self.traceable
    }

    /// The line a file's main section starts at: 2 when a file opens with a
    /// `#!` line, which the section's own source leaves out
    /// (`r[class.method.newfile.shebang]`), and 1 otherwise.
    pub fn main_section_first_line(&self) -> usize {
        if self.kind == SourceKind::Program
            && self.line(1).is_some_and(|line| line.starts_with(b"#!"))
        {
            2
        } else {
            1
        }
    }

    /// The number of physical lines, as `SOURCELINE()` with no argument reports
    /// it.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The text of physical line `n` (1-based), with its terminator
    /// excluded, or `None` if `n` is 0 or past `line_count()`.
    pub fn line(&self, n: usize) -> Option<&[u8]> {
        let index = n.checked_sub(1)?;
        let &(start, end) = self.lines.get(index)?;
        Some(&self.text[start..end])
    }

    /// The bytes a token or clause span covers, or `None` if the span runs
    /// past the end of the retained text or backwards.
    pub fn span_bytes(&self, span: Range<usize>) -> Option<&[u8]> {
        self.text.get(span)
    }

    /// The bytes that `span` covers without the line ends inside it, and every other
    /// byte as it is: the text of a clause as TRACE shows it. `None` where
    /// [`span_bytes`](Self::span_bytes) has none. Borrowed where the span lies within
    /// one line, which almost every span does, and for an empty span.
    pub fn join_span(&self, span: Range<usize>) -> Option<Cow<'_, [u8]>> {
        self.text.get(span.clone())?;
        let first = self.line_of(span.start) - 1;
        let mut pieces = self.lines[first.min(self.lines.len())..]
            .iter()
            .take_while(|&&(start, _)| start < span.end)
            .map(|&(start, end)| {
                let end = end.min(span.end);
                &self.text[start.max(span.start).min(end)..end]
            });
        let piece = pieces.next().unwrap_or_default();
        let Some(second) = pieces.next() else {
            return Some(Cow::Borrowed(piece));
        };
        let mut joined = [piece, second].concat();
        pieces.for_each(|piece| joined.extend_from_slice(piece));
        Some(Cow::Owned(joined))
    }

    /// The line's content range in the retained text, terminator excluded,
    /// or `None` if `n` is 0 or past `line_count()`. `line(n)` returns
    /// exactly `&text[line_span(n)?]`.
    pub fn line_span(&self, n: usize) -> Option<Range<usize>> {
        let index = n.checked_sub(1)?;
        let &(start, end) = self.lines.get(index)?;
        Some(start..end)
    }

    /// The 1-based physical line containing byte offset `byte`.
    pub fn line_of(&self, byte: usize) -> usize {
        // `partition_point` counts the starts that are `<= byte`; because
        // starts are 0-based and strictly increasing, that count is exactly
        // the 1-based line number containing `byte` (and clamps to the last
        // line for a byte past the end of the source). `.max(1)` only
        // matters for a source with zero lines, which no real byte offset
        // from a token can point into.
        self.lines
            .partition_point(|&(start, _)| start <= byte)
            .max(1)
    }
}

/// The range of every line in the text of a program, without its line end
/// (lex.characters.line-end). The last line may have none, and there is no empty line
/// after the last line end.
fn line_index(text: &[u8]) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let length = text[start..]
            .iter()
            .position(|byte| matches!(byte, b'\n' | b'\r'))
            .unwrap_or(text.len() - start);
        let end = start + length;
        lines.push((start, end));
        start = match text[end..] {
            [b'\r', b'\n', ..] => end + 2,
            _ => end + 1,
        };
    }
    lines
}

impl std::fmt::Debug for ProgramSource {
    /// Reports the shape rather than the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgramSource")
            .field("kind", &self.kind)
            .field("lines", &self.lines.len())
            .field("bytes", &self.text.len())
            .field("traceable", &self.traceable)
            .finish()
    }
}
