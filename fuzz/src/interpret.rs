//! INTERPRET against the same clauses written out, on generated programs.
//!
//! An input makes a body: clauses that assign, print, branch, loop, parse,
//! raise and change the numeric settings. The body runs as it stands, as the
//! text of one INTERPRET, and with an INTERPRET for each of its outer
//! clauses, and all three must print the same and end the same way
//! (`instr.interpret.run`, `instr.interpret.scope`).
//!
//! A fourth program is the body with every arithmetic result turned into
//! text before it is used, which nothing may tell apart from the result
//! itself (`num.arithmetic.deviation.174`).
//!
//! The generator writes no command, no stream or file name and no call to
//! anything but the built-in functions it lists, so a program reaches
//! nothing outside itself. Nothing it writes depends on a line number, the
//! clock or a random number.

use crate::bytes::Choices;
use crate::run::run;

const VARIABLES: [&str; 8] = ["a", "b", "c", "d", "s.1", "s.a", "s.b.2", "e"];
const NUMBERS: [&str; 20] = [
    "0",
    "1",
    "2",
    "3",
    "7",
    "10",
    "99",
    "1.5",
    "0.25",
    "1.50",
    "100",
    "1e3",
    "12345678901",
    "999999999",
    "0.000001",
    "1e-10",
    "123.456",
    "1e15",
    "5e-7",
    "4",
];
const TEXTS: [&str; 14] = [
    "''", "' '", "'abc'", "'AbC'", "' 12 '", "'1.0'", "'-3'", "'1e2'", "'a b  c'", "'0'", "'1'",
    "'x,y'", "'+5'", "'é'",
];
const INFIX: [&str; 7] = ["+", "-", "*", "/", "%", "//", "**"];
const COMPARE: [&str; 12] = [
    "=", "\\=", "<", ">", "<=", ">=", "==", "\\==", "<<", ">>", "<<=", ">>=",
];
/// Functions of one string.
const UNARY: [&str; 16] = [
    "length",
    "reverse",
    "strip",
    "words",
    "space",
    "datatype",
    "upper",
    "lower",
    "abs",
    "sign",
    "c2x",
    "symbol",
    "max",
    "min",
    "translate",
    "format",
];
/// Functions of a string and a small whole number.
const SIZED: [&str; 11] = [
    "left",
    "right",
    "center",
    "substr",
    "word",
    "subword",
    "delstr",
    "delword",
    "wordindex",
    "wordlength",
    "copies",
];
/// Functions of two strings.
const BINARY: [&str; 9] = [
    "pos", "lastpos", "wordpos", "countstr", "verify", "compare", "abbrev", "max", "min",
];

/// How deep constructs and expressions nest.
const DEPTH: usize = 3;

struct Writer<'a> {
    choices: Choices<'a>,
    /// Whether an arithmetic result is turned into text where it is made.
    as_text: bool,
}

impl Writer<'_> {
    fn leaf(&mut self) -> String {
        match self.choices.below(4) {
            0 => self.choices.pick(&NUMBERS).to_owned(),
            1 => self.choices.pick(&TEXTS).to_owned(),
            _ => self.choices.pick(&VARIABLES).to_owned(),
        }
    }

    fn arithmetic(&mut self, text: String) -> String {
        if self.as_text {
            format!("({text} || '')")
        } else {
            format!("({text})")
        }
    }

    fn expression(&mut self, depth: usize) -> String {
        if depth == 0 {
            return self.leaf();
        }
        match self.choices.below(12) {
            0..2 => self.leaf(),
            2..5 => {
                let left = self.expression(depth - 1);
                let op = self.choices.pick(&INFIX);
                // A power of a power would run for ever.
                let right = if op == "**" {
                    self.choices
                        .pick(&["0", "1", "2", "3", "5", "-1", "-2", "'x'"])
                        .to_owned()
                } else {
                    self.expression(depth - 1)
                };
                self.arithmetic(format!("{left} {op} {right}"))
            }
            5 => {
                let sign = self.choices.pick(&["-", "+"]);
                let operand = self.expression(depth - 1);
                self.arithmetic(format!("{sign}({operand})"))
            }
            6 => {
                let left = self.expression(depth - 1);
                let op = self.choices.pick(&[" ", " || "]);
                let right = self.expression(depth - 1);
                format!("({left}{op}{right})")
            }
            7 => self.condition(depth - 1),
            8 => {
                let function = self.choices.pick(&UNARY);
                let argument = self.expression(depth - 1);
                format!("{function}({argument})")
            }
            9 => {
                let function = self.choices.pick(&SIZED);
                let argument = self.expression(depth - 1);
                let size = self.choices.below(9);
                format!("{function}({argument}, {size})")
            }
            10 => {
                let function = self.choices.pick(&BINARY);
                let left = self.expression(depth - 1);
                let right = self.expression(depth - 1);
                format!("{function}({left}, {right})")
            }
            _ => {
                // TRUNC writes every digit of a huge number, so cut it first.
                let argument = self.expression(depth - 1);
                let places = self.choices.below(4);
                format!("trunc(left({argument}, 6), {places})")
            }
        }
    }

    fn condition(&mut self, depth: usize) -> String {
        match self.choices.below(8) {
            0 => "1".to_owned(),
            1 => {
                let inner = self.leaf();
                format!("(\\({inner} = 1))")
            }
            2 if depth > 0 => {
                let left = self.condition(depth - 1);
                let op = self.choices.pick(&["&", "|", "&&"]);
                let right = self.condition(depth - 1);
                format!("({left} {op} {right})")
            }
            _ => {
                let left = self.expression(depth.saturating_sub(1));
                let op = self.choices.pick(&COMPARE);
                let right = self.leaf();
                format!("({left} {op} {right})")
            }
        }
    }

    fn block(&mut self, depth: usize) -> String {
        let count = 1 + self.choices.below(3);
        (0..count)
            .map(|_| self.clause(depth) + "; ")
            .collect::<String>()
    }

    /// The body of a loop. It leaves once `zz` is long, whatever NUMERIC
    /// DIGITS is, and keeps the variables short.
    fn looped(&mut self, depth: usize) -> String {
        let exit = match self.choices.below(5) {
            0 => "leave; ",
            1 => "iterate; ",
            _ => "",
        };
        let exit = if exit.is_empty() {
            String::new()
        } else {
            format!("if {} then {exit}", self.condition(1))
        };
        format!(
            "zz = zz || '*'; if length(zz) > 40 then leave; \
             a = left(a, 30); b = left(b, 30); c = left(c, 30); d = left(d, 30); e = left(e, 30); \
             s.1 = left(s.1, 30); s.a = left(s.a, 30); s.b.2 = left(s.b.2, 30); {}{exit}{}",
            self.block(depth),
            self.block(depth),
        )
    }

    fn clause(&mut self, depth: usize) -> String {
        let kind = if self.choices.spent() {
            0
        } else {
            self.choices.below(if depth == 0 { 10 } else { 18 })
        };
        match kind {
            0 => "nop".to_owned(),
            1..5 => {
                let to = self.choices.pick(&VARIABLES);
                let value = self.expression(DEPTH);
                format!("{to} = {value}; {}", shortened(to))
            }
            5 => format!("say {}", self.expression(DEPTH)),
            6 => {
                let setting = match self.choices.below(4) {
                    0 => format!("fuzz {}", self.choices.below(4)),
                    1 => self
                        .choices
                        .pick(&["form engineering", "form scientific"])
                        .to_owned(),
                    _ => format!("digits {}", 1 + self.choices.below(22)),
                };
                format!("numeric {setting}")
            }
            7 => format!(
                "drop {}",
                self.choices.pick(&["a", "b", "s.", "s.1", "s.a"])
            ),
            8 => {
                let source = self.expression(1);
                let option = self.choices.pick(&["", "upper ", "caseless "]);
                let template = self.choices.pick(&[
                    "a b",
                    "a ',' b",
                    "a 3 b",
                    "b +2 c .",
                    ". d",
                    "a (b) c",
                    "a =(c) d",
                    "s.1 ' ' s.a",
                ]);
                format!("parse {option}value {source} with {template}")
            }
            9 => {
                let to = self.choices.pick(&["+", "-", "*", "||"]);
                let name = self.choices.pick(&VARIABLES);
                format!("{name} {to}= {}; {}", self.leaf(), shortened(name))
            }
            10 | 11 => {
                let test = self.condition(2);
                let then = self.block(depth - 1);
                if self.choices.flag() {
                    let other = self.block(depth - 1);
                    format!("if {test} then do; {then}end; else do; {other}end")
                } else {
                    format!("if {test} then do; {then}end")
                }
            }
            12..15 => {
                let header = match self.choices.below(6) {
                    0 => format!("do {}", self.choices.below(4)),
                    1 => {
                        let (from, to) = (self.leaf(), self.leaf());
                        let by = self
                            .choices
                            .pick(&["", " by 2", " by -1", " by 0.5", " for 3"]);
                        format!("do i = {from} to {to}{by}")
                    }
                    2 => format!("do while {}", self.condition(1)),
                    3 => format!("do until {}", self.condition(1)),
                    4 => format!("do i = 1 to 3 while {}", self.condition(1)),
                    _ => format!("do i over .array~of({}, {})", self.leaf(), self.leaf()),
                };
                format!("{header}; {}end", self.looped(depth - 1))
            }
            15 => {
                let first = self.condition(1);
                let then = self.block(depth - 1);
                let second = self.condition(1);
                let other = self.block(depth - 1);
                let last = self.block(depth - 1);
                format!(
                    "select; when {first} then do; {then}end; when {second} then do; {other}end; otherwise {last}end"
                )
            }
            16 => {
                let subject = self.leaf();
                let first = self.leaf();
                let then = self.block(depth - 1);
                let last = self.block(depth - 1);
                format!(
                    "select case {subject}; when {first} then do; {then}end; otherwise {last}end"
                )
            }
            _ => {
                let body = self.block(depth - 1);
                let handler = self.block(depth - 1);
                format!("do; {body}catch syntax; say 'caught'; {handler}finally; say 'done'; end")
            }
        }
    }
}

/// The clause that cuts `name` once it is long, right after its assignment. A
/// cut at another place can reach another element, because `s.b.2` is a
/// different one after `b` changes.
fn shortened(name: &str) -> String {
    format!("if length({name}) > 200 then {name} = left({name}, 30)")
}

fn clauses(data: &[u8], as_text: bool) -> Vec<String> {
    let mut writer = Writer {
        choices: Choices::new(data),
        as_text,
    };
    let mut clauses = Vec::new();
    while clauses.len() < 12 && !writer.choices.spent() {
        clauses.push(writer.clause(DEPTH));
    }
    clauses
}

/// Each body as a routine of one program, with the variables set before it
/// and printed after it, or the code of the error that ended it. One program
/// for all of them, because starting one costs more than running it.
fn program(bodies: &[String]) -> String {
    let shown = VARIABLES
        .map(|name| format!("'[' || {name} || ']'"))
        .join(" || ");
    let mut program = String::new();
    for at in 0..bodies.len() {
        program += &format!("call body{at}\nsay '{SEPARATOR}'\n");
    }
    program += "exit\n";
    for (at, body) in bodies.iter().enumerate() {
        program += &format!(
            "body{at}: procedure\nsignal on syntax name failed{at}\n\
             a = 1; b = 'two'; c = 3.0; d = ''; e = -4; s. = 5; zz = ''; i = 0\n\
             {body}\n\
             say {shown} digits() fuzz() form()\nreturn\n\
             failed{at}:\nsay condition('o')~code {shown} digits() fuzz() form()\nreturn\n"
        );
    }
    program
}

/// What the program prints between two bodies.
const SEPARATOR: &str = "=== next ===";

pub fn exercise_interpret(data: &[u8]) {
    let body = clauses(data, false);
    if body.is_empty() {
        return;
    }
    let each: Vec<_> = body
        .iter()
        .map(|clause| format!("interpret \"{clause}\""))
        .collect();
    let program = program(&[
        body.join("\n"),
        format!("interpret \"{}\"", body.join("; ")),
        each.join("\n"),
        clauses(data, true).join("\n"),
    ]);
    let ran = run(&program);
    assert_eq!(ran.error, None, "{program}");
    let printed: Vec<_> = ran
        .output
        .split_terminator(&format!("{SEPARATOR}\n"))
        .collect();
    assert_eq!(printed.len(), 4, "{program}");
    for other in &printed[1..] {
        assert_eq!(printed[0], *other, "{program}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A loop here makes `s.b.2` eight times as long and then empties `b`, so the
    /// cut at the start of the next round reaches another element.
    #[test]
    fn an_element_whose_tail_changes_stays_short() {
        exercise_interpret(include_bytes!("../seeds/interpret/changed-tail"));
    }

    #[test]
    fn fixed_inputs_agree() {
        exercise_interpret(&[]);
        for seed in 1..40u8 {
            let data: Vec<u8> = (0..200u8)
                .map(|at| at.wrapping_mul(seed).wrapping_add(at ^ seed))
                .collect();
            exercise_interpret(&data);
        }
    }
}
