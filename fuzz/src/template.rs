//! PARSE against a second template engine, written from the parsing chapter
//! of the specification and from nothing of the interpreter.
//!
//! An input picks a source, the options and the templates. The program parses
//! twice in the same routine, because the second pass takes what the first
//! one prepared, and prints every target after each. The model works on the
//! same templates and says what each pass must print.

use std::fmt::Write;

use crate::bytes::Choices;
use crate::run::run;

const TARGETS: usize = 5;

#[derive(Clone, Copy, Debug)]
enum Target {
    Variable(usize),
    Period,
}

/// A number or a string of a trigger: written in the template, or in the
/// parentheses as a variable, which an earlier piece may have assigned.
#[derive(Clone, Debug)]
enum Operand<T> {
    Written(T),
    Variable(usize),
}

#[derive(Clone, Debug)]
enum Trigger {
    Text(Operand<Vec<u8>>),
    /// The sign: none, `=`, `+`, `-`, `>` or `<`.
    Place(Option<u8>, Operand<usize>),
}

#[derive(Clone, Debug)]
enum Element {
    Target(Target),
    Trigger(Trigger),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fold {
    Keep,
    Upper,
    Lower,
}

#[derive(Clone, Copy, Debug)]
enum Source {
    Value,
    Variable,
    Arguments,
}

struct Case {
    source: Source,
    fold: Fold,
    caseless: bool,
    interpreted: bool,
    strings: Vec<Option<Vec<u8>>>,
    before: Vec<Vec<u8>>,
    templates: Vec<Vec<Element>>,
}

/// Few characters, so that patterns match, whitespace runs meet and a piece
/// can be a number.
const ALPHABET: &[u8] = b"ab AB\t12,0.\xc9";

fn text(choices: &mut Choices, longest: usize) -> Vec<u8> {
    let length = choices.below(longest + 1);
    (0..length).map(|_| choices.pick(ALPHABET)).collect()
}

fn read_case(choices: &mut Choices) -> Case {
    let source = choices.pick(&[Source::Value, Source::Variable, Source::Arguments]);
    let fold = choices.pick(&[Fold::Keep, Fold::Upper, Fold::Lower]);
    let caseless = choices.flag();
    let interpreted = choices.flag();
    let mut strings: Vec<_> = match source {
        Source::Arguments => (0..choices.below(4))
            .map(|_| choices.flag().then(|| text(choices, 20)))
            .collect(),
        _ => vec![Some(text(choices, 40))],
    };
    // A comma that ends a line would continue it.
    while strings.last() == Some(&None) {
        strings.pop();
    }
    let before = (0..TARGETS)
        .map(|at| {
            if choices.flag() {
                text(choices, 3)
            } else {
                at.to_string().into_bytes()
            }
        })
        .collect();
    let mut templates = vec![Vec::new()];
    for _ in 0..24 {
        if choices.spent() {
            break;
        }
        let element = match choices.below(12) {
            0..4 => Element::Target(Target::Variable(choices.below(TARGETS))),
            4 => Element::Target(Target::Period),
            5 => {
                templates.push(Vec::new());
                continue;
            }
            6 => Element::Trigger(Trigger::Text(Operand::Variable(choices.below(TARGETS)))),
            7 | 8 => Element::Trigger(Trigger::Text(Operand::Written(text(choices, 3)))),
            _ => {
                let sign = choices.pick(&[
                    None,
                    Some(b'='),
                    Some(b'+'),
                    Some(b'-'),
                    Some(b'>'),
                    Some(b'<'),
                ]);
                let number = if sign.is_some() && choices.below(3) == 1 {
                    Operand::Variable(choices.below(TARGETS))
                } else {
                    // Half of them at the edges: 0 and 1 have cases of their own.
                    let most = choices.pick(&[2, 4, 12, 50]);
                    Operand::Written(choices.below(most))
                };
                Element::Trigger(Trigger::Place(sign, number))
            }
        };
        templates.last_mut().unwrap().push(element);
    }
    Case {
        source,
        fold,
        caseless,
        interpreted,
        strings,
        before,
        templates,
    }
}

fn literal(bytes: &[u8]) -> String {
    let digits: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("'{digits}'x")
}

impl Case {
    fn template(&self) -> String {
        let written = |elements: &Vec<Element>| {
            let mut out = String::new();
            for element in elements {
                out.push(' ');
                match element {
                    Element::Target(Target::Variable(at)) => write!(out, "v{at}").unwrap(),
                    Element::Target(Target::Period) => out.push('.'),
                    Element::Trigger(Trigger::Text(Operand::Written(text))) => {
                        out.push_str(&literal(text));
                    }
                    Element::Trigger(Trigger::Text(Operand::Variable(at))) => {
                        write!(out, "(v{at})").unwrap();
                    }
                    Element::Trigger(Trigger::Place(sign, number)) => {
                        out.extend(sign.map(char::from));
                        match number {
                            Operand::Written(number) => write!(out, "{number}").unwrap(),
                            Operand::Variable(at) => write!(out, "(v{at})").unwrap(),
                        }
                    }
                }
            }
            out
        };
        let templates: Vec<_> = self.templates.iter().map(written).collect();
        // The semicolon keeps a comma at the end from continuing the line.
        templates.join(",") + ";"
    }

    fn program(&self) -> String {
        let options = format!(
            "{}{}",
            match self.fold {
                Fold::Keep => "",
                Fold::Upper => "upper ",
                Fold::Lower => "lower ",
            },
            if self.caseless { "caseless " } else { "" }
        );
        let template = self.template();
        let string = |at: usize| self.strings[at].as_deref().map(literal).unwrap_or_default();
        let (set, parse) = match self.source {
            Source::Value => (
                String::new(),
                format!("parse {options}value {} with{template}", string(0)),
            ),
            Source::Variable => (
                format!("s = {}", string(0)),
                format!("parse {options}var s{template}"),
            ),
            Source::Arguments => (String::new(), format!("parse {options}arg{template}")),
        };
        let parse = if self.interpreted {
            format!("interpret \"{parse}\"")
        } else {
            parse
        };
        let arguments: Vec<_> = (0..self.strings.len()).map(string).collect();
        let arguments = match self.source {
            Source::Arguments => arguments.join(", "),
            _ => String::new(),
        };
        let before: String = (0..TARGETS)
            .map(|at| format!("v{at} = {}\n", literal(&self.before[at])))
            .collect();
        let shown: Vec<_> = (0..TARGETS).map(|at| format!("c2x(v{at})")).collect();
        let shown = shown.join("'|'");
        format!(
            "do 2\n  call once {arguments}\nend\nexit\n\
             once:\nsignal on syntax name failed\n{before}{set}\n{parse}\nsay 'ok' {shown}\nreturn\n\
             failed:\nsay condition('o')~code {shown}\nreturn\n"
        )
    }

    /// What one pass prints.
    fn expected(&self) -> String {
        let mut values = self.before.clone();
        let mut ending = "ok";
        for (at, template) in self.templates.iter().enumerate() {
            let mut string = match self.strings.get(at) {
                Some(Some(string)) => string.clone(),
                _ => Vec::new(),
            };
            match self.fold {
                Fold::Keep => {}
                Fold::Upper => string.make_ascii_uppercase(),
                Fold::Lower => string.make_ascii_lowercase(),
            }
            if parse(&string, template, self.caseless, &mut values).is_err() {
                ending = "26.4";
                break;
            }
        }
        let shown: Vec<String> = values
            .iter()
            .map(|value| value.iter().map(|b| format!("{b:02X}")).collect())
            .collect();
        format!("{ending} {}\n", shown.join("|"))
    }
}

/// The value of a position (`parse.patterns.number`), under the default
/// NUMERIC DIGITS: whole, not negative, and of at most nine digits.
fn position(text: &[u8]) -> Result<usize, ()> {
    let number = correxxt_num::Number::parse_bytes(text).ok_or(())?;
    let whole = number.whole_value(9).ok_or(())?;
    usize::try_from(whole).map_err(|_| ())
}

/// `parse.patterns.string`: where `pattern` first occurs from `from` on.
fn find(string: &[u8], pattern: &[u8], from: usize, caseless: bool) -> Option<usize> {
    if pattern.is_empty() {
        return None;
    }
    (from..string.len()).find(|at| {
        string.get(*at..at + pattern.len()).is_some_and(|found| {
            if caseless {
                found.eq_ignore_ascii_case(pattern)
            } else {
                found == pattern
            }
        })
    })
}

/// `parse.templates.words` and `parse.templates.last`.
fn assign(piece: &[u8], targets: &[Target], values: &mut [Vec<u8>]) {
    let white = |b: &u8| matches!(b, b' ' | b'\t');
    let mut rest = piece;
    for (at, target) in targets.iter().enumerate() {
        let taken = if at + 1 == targets.len() {
            rest
        } else {
            let start = rest.iter().position(|b| !white(b)).unwrap_or(rest.len());
            let word = &rest[start..];
            let end = word.iter().position(white).unwrap_or(word.len());
            rest = word.get(end + 1..).unwrap_or_default();
            &word[..end]
        };
        if let Target::Variable(at) = target {
            values[*at] = taken.to_vec();
        }
    }
}

/// One template on one string. An error leaves the targets of the pieces
/// before it assigned (`parse.index.order`).
fn parse(
    string: &[u8],
    template: &[Element],
    caseless: bool,
    values: &mut [Vec<u8>],
) -> Result<(), ()> {
    let length = string.len();
    // The last break, a span of the string: a point is one of no length.
    let (mut start, mut end) = (0, 0);
    let mut targets = Vec::new();
    for element in template {
        let trigger = match element {
            Element::Target(target) => {
                targets.push(*target);
                continue;
            }
            Element::Trigger(trigger) => trigger,
        };
        let piece;
        match trigger {
            Trigger::Text(operand) => {
                let pattern = match operand {
                    Operand::Written(pattern) => pattern.clone(),
                    Operand::Variable(at) => values[*at].clone(),
                };
                match find(string, &pattern, end, caseless) {
                    Some(at) => {
                        piece = end..at;
                        (start, end) = (at, at + pattern.len());
                    }
                    None => {
                        piece = end..length;
                        (start, end) = (length, length);
                    }
                }
            }
            Trigger::Place(sign, operand) => {
                let number = match operand {
                    Operand::Written(number) => *number,
                    Operand::Variable(at) => position(&values[*at])?,
                };
                // `from` to `to`, or to the end where that is no way forward.
                let forward = |from: usize, to: usize| from..if to > from { to } else { length };
                let to;
                (piece, to) = match sign {
                    None | Some(b'=') => {
                        let to = number.max(1).min(length + 1) - 1;
                        (forward(end, to), to)
                    }
                    Some(b'+') => {
                        let to = (start + number).min(length);
                        (forward(start, to), to)
                    }
                    Some(b'-') => {
                        let to = start.saturating_sub(number);
                        (forward(start, to), to)
                    }
                    Some(b'>') => {
                        let to = (start + number).min(length);
                        (start..to, to)
                    }
                    _ => (start.saturating_sub(number)..start, start),
                };
                (start, end) = (to, to);
            }
        }
        assign(&string[piece], &targets, values);
        targets.clear();
    }
    assign(&string[end..], &targets, values);
    Ok(())
}

pub fn exercise_template(data: &[u8]) {
    let case = read_case(&mut Choices::new(data));
    let program = case.program();
    let ran = run(&program);
    assert_eq!(ran.output, case.expected().repeat(2), "{program}");
    assert_eq!(ran.error, None, "{program}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model against an answer of each rule's example.
    #[test]
    fn the_model_answers_the_examples() {
        let word = |at| Element::Target(Target::Variable(at));
        let place = |sign, n| Element::Trigger(Trigger::Place(sign, Operand::Written(n)));
        let text = |t: &[u8]| Element::Trigger(Trigger::Text(Operand::Written(t.to_vec())));
        let parsed = |string: &[u8], template: &[Element]| {
            let mut values = vec![b"?".to_vec(); 3];
            parse(string, template, false, &mut values).unwrap();
            let shown: Vec<_> = values
                .iter()
                .map(|v| String::from_utf8_lossy(v).into_owned())
                .collect();
            shown.join("|")
        };
        assert_eq!(
            parsed(b"  alpha   beta  gamma ", &[word(0), word(1)]),
            "alpha|  beta  gamma |?"
        );
        assert_eq!(
            parsed(
                b"id=42;tag",
                &[word(0), text(b"="), word(1), text(b";"), word(2)]
            ),
            "id|42|tag"
        );
        assert_eq!(
            parsed(
                b"abcdefghij",
                &[
                    word(0),
                    place(None, 5),
                    word(1),
                    place(Some(b'-'), 2),
                    word(2)
                ]
            ),
            "abcd|efghij|cdefghij"
        );
        assert_eq!(
            parsed(
                b"abcdefghij",
                &[
                    word(0),
                    place(None, 5),
                    word(1),
                    place(Some(b'<'), 2),
                    word(2)
                ]
            ),
            "abcd|cd|efghij"
        );
        assert_eq!(
            parsed(b"abcdef", &[word(0), place(Some(b'>'), 0), word(1)]),
            "|abcdef|?"
        );
        assert_eq!(
            parsed(b"abcdef", &[word(0), place(Some(b'+'), 0), word(1)]),
            "abcdef|abcdef|?"
        );
    }

    #[test]
    fn fixed_inputs_agree() {
        exercise_template(&[]);
        for seed in 0..60u8 {
            let data: Vec<u8> = (0..90u8)
                .map(|at| at.wrapping_mul(seed).wrapping_add(at ^ seed))
                .collect();
            exercise_template(&data);
        }
    }
}
