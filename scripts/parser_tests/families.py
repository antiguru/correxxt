"""Small programs made by rule: every arrangement of a few pieces, in families.

`FAMILIES` has each family with its mode, which says what is done with a program (`driver.rex`),
and the function that makes the programs. A family gives the same programs in the same order every
time, since the checksums of `corpus/parser/checksums.txt` count on it.
"""

from itertools import product
from pathlib import Path
import re

import random_programs

FAMILIES = {}
CORPUS = Path(__file__).resolve().parents[2] / "corpus/parser"


def family(mode):
    def add(function):
        FAMILIES[function.__name__.replace("_", "-")] = (mode, function)
        return function

    return add


def words(pieces, shortest, longest):
    """Every sequence of `shortest` to `longest` pieces."""
    for length in range(shortest, longest + 1):
        yield from product(pieces, repeat=length)


def programs(name):
    """The programs of a family without its repetitions, as bytes."""
    seen = set()
    for text in FAMILIES[name][1]():
        if text not in seen:
            seen.add(text)
            yield text.encode("latin-1")


# ---- characters and tokens ----
@family("translate")
def every_byte():
    for b in range(256):
        if b == 10:
            continue
        c = chr(b)
        for f in (
            "say 1{}2", "{}", "{}x = 2", "x{}= 2", "x {} 2", "say a{}", "say {}a", "say 'a{}b'",
            'say "a{}b"', "say '4{}1'x", "say '1{}1111'b", "say ''{}", "say 'a'{}", "/*{}*/ nop",
            "/*{}/ */ nop", 'nop --{} "', "::routine r{}", "lab{}: nop", "#!{}", "say 1 /*",
            "x{}y = 1", "a{}(1)", "{}'x'", "a~{}b", "a~b{}",
        ):
            yield f.format(c)


@family("interpret")
def every_byte_in_interpret():
    for b in range(256):
        c = chr(b)
        for f in (
            "say 1{}2", "{}", "x{}= 2", "say 'a{}b'", 'say "a{}b"', "say '4{}1'x",
            "say '1{}1111'b", "/*{}*/ nop", 'nop --{} "', "lab{}: nop", "{}:: nop",
        ):
            yield f.format(c)


OPERATOR_CHARACTERS = "+-*/%|&=<>\\~"


@family("call")
def operators():
    for w in words(OPERATOR_CHARACTERS, 1, 3):
        s = "".join(w)
        yield f"return 6{s}2"
        yield f"return 1{s}0"


@family("translate")
def operators_long():
    for w in words(OPERATOR_CHARACTERS, 4, 4):
        yield f'return 6{"".join(w)}2'


@family("call")
def operators_apart():
    for w in words(OPERATOR_CHARACTERS, 2, 3):
        for g in (" ", "/*c*/", "\t ", ",\n", "-\n"):
            yield f"return 6 {g.join(w)} 2"


@family("call")
def operators_first():
    for w in words(OPERATOR_CHARACTERS, 1, 3):
        s = "".join(w)
        yield f"a=1; return {s}a"
        yield f"return {s}1"


@family("translate")
def operators_last():
    for w in words(OPERATOR_CHARACTERS, 1, 3):
        s = "".join(w)
        yield f"x = a{s}"
        yield f"a{s}"
        yield f"a {s}; nop"


@family("call")
def operators_assign():
    for w in words(OPERATOR_CHARACTERS, 1, 3):
        s = "".join(w)
        for p in (
            "a = 6; a{}2; return a", "a. = 6; a.b{}2; return a.b",
            "a = .array~of(6); a[1]{}2; return a[1]", "a = 6; a {}/**/2; return a",
        ):
            yield p.format(s)


@family("translate")
def operators_assign_odd():
    for w in words("+-*/%|&=", 1, 3):
        s = "".join(w)
        for l in (
            "1", ".a", '"a"', "f(1)", "a~b", "a~b(1)", "(a)", "a b", "a[1]~c", "say", ".", "1e2",
            "a~~b", "::a",
        ):
            yield f"{l}{s}2"


@family("call")
def symbols():
    for w in words("1a.e+-", 1, 5):
        s = "".join(w)
        if s[0] in "+-" or "--" in s:
            continue
        yield f'return {s} || "|"'


@family("call")
def symbols_more():
    for w in words("0E5e!?_.", 1, 4):
        yield f'return {"".join(w)}'
    for s in (
        "1e+5", "1e5", "1.e5", ".1e5", "1e-5", "12E+07", "1e+", "1e", "1e+a", "1e+5a", "1e+5.",
        "1e+5.5", "1.2.3e+5", "a1e+5", "1e+5e+5", "1ee+5", "1e5+5", "..5", "5..", ".5.", "5.5.",
        ".e+5", "5.e+5", "1E 5", "1E +5", "1E+ 5", "1E+/**/5", "1E/**/+5", "1e+5(2)", "2(1)",
        '1e+5"x"', "1e+5'x'", "0x", "1x", "1b", "x1", "1_000", "1!", "?", "!", "_", "a.", "a..",
        "a.b.", "a.1", "a.1.2", "a.b.c.d", ".a.b", ".1a", ".1.", ".a", ".true", ".false", ".nil",
        "1.", "1.0", "00", "000.00",
    ):
        for t in (
            "return {}", "return {} 1", "return {}1", "return 1{}", "return a{}", "return {}a",
            "return -{}", "return +{}",
        ):
            yield t.format(s)


@family("translate")
def symbols_as_target():
    for w in words("a1.e!", 1, 4):
        s = "".join(w)
        for t in (
            "{} = 1", "drop {}", "do {} = 1 to 2; end", "parse arg {}", "use arg {}",
            "procedure expose {}", "{} += 1", "drop ({})", "parse var {} b", "do {} over b; end",
            "expose {}", "use local {}",
        ):
            yield t.format(s)


@family("translate")
def symbols_as_name():
    for w in words("a1.e!", 1, 3):
        s = "".join(w)
        for t in (
            "{}: nop", "call {}", "signal {}", "{}(1)", "do label {}; end {}", "leave {}",
            "iterate {}", "signal on user {}", "call on halt name {}", "x = >{}", "use arg >{}",
            "a~{}", "a~b:{}", "a:{}", "{}:a", "address {}", "numeric digits {}", "trace {}",
            "raise user {}", "::routine {}", "::class {}", "::class a%0A::attribute {}",
            "::constant {} {}", "::options digits {}", "::class a subclass {}",
            "::method {}%0Anop", '::method a attribute external "LIBRARY {}"',
            "::resource {}%0A::END", "throw syntax {}", "do%0Acatch syntax {}%0Aend",
        ):
            yield t.format(*[s] * t.count("{}")).replace("%0A", "\n")


@family("call")
def hex_strings():
    for w in words("012ag \t", 0, 4):
        s = "".join(w)
        for x in "xb":
            yield f"return '{s}'{x}"


@family("call")
def hex_groups():
    for w in words(range(0, 6), 1, 4):
        yield "return '" + " ".join("4142434445"[:n] for n in w) + "'x"
    for w in words((0, 1, 2, 3, 4, 5, 7, 8, 9, 12, 16), 1, 3):
        yield "return '" + " ".join("0100000101000010"[:n] for n in w) + "'b"


@family("call")
def quotes():
    for w in words("'\"axb ", 1, 5):
        yield f'return {"".join(w)}'


@family("call")
def after_a_string():
    for q in ("'41'", '"41"', "''"):
        for w in words("xXbB1a.( '!", 1, 2):
            yield f'return {q}{"".join(w)}'
        for t in ("x", "X", "b", "B"):
            for u in (
                "''", "(1)", "/**/", "/**/y", "/**/'a'", ".", "~length", "[1]", " y", ";y", ",1",
                "+1", "||1", "=1", ":", "'x", '"x',
            ):
                yield f"return {q}{t}{u}"


@family("translate")
def comments():
    for w in words("/*-a \n'", 1, 5):
        yield "say 1" + "".join(w)


@family("translate")
def comments_first():
    for w in words("/*-;\na", 1, 5):
        yield "".join(w)


@family("call")
def continuations():
    for w in words((",", "-", "--", " ", "/*", "*/", "\n", "1", ";"), 1, 5):
        yield "return 1" + "".join(w)


@family("call")
def continuations_tokens():
    tokens = ("a", "'b'", "1", "(2)", "||", "+", "=", "~length", ",", "a(", ".c")
    joins = (
        ",\n", "-\n", ", \n", " ,\n", ",--c\n", ",/*c*/\n", "-  /*c\n*/\n", ",\n\n", ",\n;",
        ",\n,\n", ",,\n", "-,\n", ",-\n", " - \n ", "\n", "/**/\n", " ",
    )
    for l in tokens:
        for c in joins:
            for r in tokens:
                yield f"return {l}{c}{r}"


@family("translate")
def labels():
    pieces = (
        "a", "'b'", "1", ".", ".c", ":", "::", " ", ";", "\n", "=", "nop", "/**/", "(", "a.b",
        ",\n",
    )
    for w in words(pieces, 1, 4):
        yield "".join(w)


# ---- expressions ----
EXPRESSION_TOKENS = (
    "a", "1", "'s'", ".b", "(", "(1)", ")", "[", "]", "~", "~~", ",", "+", "\\", "<", ">", "**",
    "||", "=", ":", "f(", " ",
)


@family("translate")
def expressions():
    for w in words(EXPRESSION_TOKENS, 1, 4):
        yield "x = " + "".join(w)


@family("translate")
def expressions_as_clause():
    for w in words(EXPRESSION_TOKENS, 1, 3):
        yield "".join(w)
    for w in words(EXPRESSION_TOKENS, 1, 3):
        yield "a~b" + "".join(w)
    for w in words(EXPRESSION_TOKENS, 1, 3):
        yield "call a " + "".join(w)
    for w in words(EXPRESSION_TOKENS, 1, 3):
        yield "f(" + "".join(w)


@family("call")
def precedence():
    # An abuttal needs something between two numbers: the null string.
    operators = (
        "+", "-", "*", "/", "%", "//", "**", "||", " ", "''", "=", "\\=", "==", ">", "<", ">=",
        "<=", "<>", ">>", "<<", "\\==", "&", "|", "&&",
    )
    for a, b in product(operators, repeat=2):
        for x, y, z in ((1, 1, 0), (2, 3, 2), (1, 0, 1)):
            yield f"return {x}{a}{y}{b}{z}"
            yield f"return {x}{a}-{y}{b}+{z}"
            yield f"return ({x}{a}{y}){b}{z}"
            yield f"return {x}{a}({y}{b}{z})"
            yield f"return -{x}{a}\\{y}{b}{z}"


ARGUMENT_ROUTINES = """\
::routine f
 return arg() || "/"arg(1,"e")arg(2,"e")arg(3,"e")
::routine a
 return "A"arg()
::routine b
 return "B"arg()"""


@family("call")
def argument_lists():
    for w in words((",", "1", "a(", "b(", ")", "[1]", " "), 1, 5):
        s = "".join(w)
        yield f"return f({s})\n{ARGUMENT_ROUTINES}"


@family("call")
def array_lists():
    for w in words((",", "1", "(", ")", "a", " "), 1, 6):
        yield f'return {"".join(w)}'


# ---- instructions ----
KEYWORDS = """
    address arg call do drop else end exit expose forward guard if interpret iterate leave
    loop nop numeric options otherwise parse procedure pull push queue raise reply return
    say select signal then trace use when catch finally throw
""".split()
SUBKEYWORDS = """
    additional append arg arguments array by case class continue counter description digits
    engineering error exit expose false for forever form fuzz index inherit input item label
    local message name noinherit normal off on output over replace return scientific stem
    stream strict then to true until using value when while with any failure halt lostdigits
    nomethod nostring notready novalue propagate syntax user caseless linein lower pull
    source upper var version all
""".split()
OPERANDS = (
    "", "a", "a.", "a.b", "1", ".a", ".", "'x'", "(a)", "()", "(", ")", ",", ";", "=", "==", "+",
    "-1", "*", "\\", "~", "~~", "[", "]", ":", "::", "a~b", "a[1]", ">a", "<a.", "+=", "a = 1",
    "a, b", "a b", "(a", "a)", "1 2", "...", "(a, b)", "then", "1 then nop", "1 then", "2; end",
    "a: nop",
)


@family("translate")
def keyword_and_token():
    for k in KEYWORDS:
        for g in ("", " "):
            for t in OPERANDS:
                yield k + g + t
        for t in OPERANDS:
            for u in OPERANDS:
                yield f"{k} {t} {u}"


@family("translate")
def keyword_and_word():
    for k in KEYWORDS:
        for s in SUBKEYWORDS:
            for t in OPERANDS:
                yield f"{k} {s} {t}"


@family("interpret")
def keyword_in_interpret():
    for k in KEYWORDS:
        for t in OPERANDS:
            yield f"{k} {t}"
        for t in (
            "a", "1", "'x'", "on a", "value a", "a = 1", "expose a", "arg a", "local a",
            "syntax 1", "1; end",
        ):
            yield f"nop; {k} {t}"


@family("translate")
def keyword_two_words():
    subkeywords = [s for s in SUBKEYWORDS if s not in ("true", "false", "noinherit", "inherit")]
    for k in (
        "address", "call", "do", "forward", "guard", "loop", "numeric", "parse", "raise", "select",
        "signal", "use", "catch", "throw", "procedure", "trace",
    ):
        for s in subkeywords:
            for t in subkeywords:
                yield f"{k} {s} {t} x"


def sequences(head, pieces, lo, hi, tail=""):
    for w in words(pieces, lo, hi):
        yield head + " ".join(w) + tail


@family("translate")
def do_options():
    pieces = (
        "i = 1", "to 3", "by 1", "for 2", "while 1", "until 1", "i over a", "over a", "forever",
        "label x", "counter c", "with", "index i", "item j", "5", "(a)",
    )
    yield from sequences("do ", pieces, 1, 4, "; end")


@family("translate")
def loop_options():
    pieces = (
        "i = 1", "to 3", "by 1", "for 2", "while 1", "until 1", "i over a", "over a", "forever",
        "label x", "counter c", "with", "index i", "item j", "5", "(a)",
    )
    yield from sequences("loop ", pieces, 0, 3, "; end")
    more = (
        "label", "counter", "with", "index", "item", "forever", "while", "until", "to", "by",
        "for", "over", "=", "==", "a", "1", "'x'", "+=", "(",
    )
    for d in ("do ", "loop "):
        yield from sequences(d, more, 1, 3, "; end")
    for a in more:
        for b in more:
            yield from (f"do {a} {b} {c} 3; end" for c in more)


@family("translate")
def forward_options():
    pieces = (
        "to", "(x)", "'m'", "class", "message", "arguments", "array", "continue", "(1, 2)", "a",
        "1", ".a",
    )
    yield from sequences("forward ", pieces, 0, 4)


@family("translate")
def raise_options():
    pieces = (
        "description", "additional", "array", "(1)", "(1, 2)", "'x'", "return", "exit", "a", "1",
        "-1", "+ 2", ".a",
    )
    for c in (
        "syntax", "error", "failure", "halt", "user", "user u", "propagate", "novalue", "any",
        "foo",
    ):
        for k in ("raise", "throw"):
            yield from sequences(f"{k} {c} ", pieces, 0, 3)


@family("translate")
def address_options():
    pieces = (
        "a", "'c'", "with", "input", "output", "error", "normal", "stem", "s.", "stream", "'f'",
        "using", "(x)", "append", "replace", "value",
    )
    yield from sequences("address ", pieces, 0, 4)


@family("translate")
def address_with():
    pieces = (
        "input", "output", "error", "normal", "stem", "s.", "stream", "'f'", "using", "(x)",
        "append", "replace", "a",
    )
    yield from sequences("address a with ", pieces, 3, 4)
    phrases = (
        "input normal", "output normal", "error normal", "input stem s.", "output append stem s.",
        "error replace stream f", "error using (x)", "output stream 'f'", "input using a",
        "output append normal", "input append stem s.",
    )
    yield from sequences("address a 'c' with ", phrases, 1, 3)


@family("translate")
def parse_templates():
    pieces = (
        "a", ".", ",", "1", "+", "-", "=", "<", ">", "(a)", "'x'", "(", ")", "a.b", "a~b", "*",
    )
    yield from sequences("parse arg ", pieces, 0, 4)


@family("translate")
def parse_sources():
    pieces = (
        "upper", "lower", "caseless", "arg", "linein", "pull", "source", "version", "var", "value",
        "with", "a", "1", "(b)", "'x'",
    )
    yield from sequences("parse ", pieces, 0, 4)
    yield from sequences("arg ", pieces, 0, 2)
    yield from sequences("pull ", pieces, 0, 2)


@family("translate")
def use_arg():
    pieces = ("a", ",", "=", "1", "(x)", "...", ">", "<", "a.", "a.b", "a~b", "'s'", "+")
    yield from sequences("use arg ", pieces, 0, 4)
    yield from sequences("use strict arg ", pieces, 0, 3)
    yield from sequences("use local ", pieces, 0, 3)
    yield from sequences("use ", pieces + ("arg", "strict", "local"), 0, 3)


@family("translate")
def traps():
    conditions = (
        "any", "error", "failure", "halt", "lostdigits", "nomethod", "nostring", "notready",
        "novalue", "propagate", "syntax", "user", "foo", "'halt'", "1", "",
    )
    for k in ("signal", "call"):
        for o in ("on", "off"):
            for c in conditions:
                for t in (
                    "", "name", "name a", "name 'a'", "name a b", "a", "u", "u name", "u name a",
                    "u name (a)", "name 1", "name .a", "1", '"u"', "u v", "name name",
                    "name name name", ", a", "= 1",
                ):
                    yield f"{k} {o} {c} {t}"


@family("translate")
def catch_clauses():
    pieces = (
        "c =", "syntax", "error", "failure", "user", "u", "halt", "any", ",", "1", "40.1",
        "'40.*'", "-", "+", "a", "propagate", "a.", ".5",
    )
    yield from sequences("do; catch ", pieces, 0, 3, "; end")


@family("translate")
def catch_numbers():
    for w in words("4019.*", 1, 4):
        s = "".join(w)
        yield f"do; catch syntax '{s}'; end"
        if s[0] != "*" and "*" not in s:
            yield f"do; catch syntax {s}; end"
    for n in range(0, 101):
        yield f"do; catch syntax {n}; end"
        yield f"do; catch syntax {n}.1; end"
        yield f'do; catch syntax "{n}.1000"; end'
    for s in (
        "1e1", "4e1", "40.", "040", "40.01", "40.1e1", "40.999", "40.1000", " 40", "40 ", "-40",
        "+40", "40.*", "*", "*.*", "4*", "40.*1", "",
    ):
        for k in ("syntax", "error", "failure", "halt"):
            yield f"do; catch {k} '{s}'; end"
            yield f"do; catch {k} {s}; end"


@family("translate")
def return_codes():
    """The numbers after ERROR, FAILURE and SYNTAX with their signs, and those of settings."""
    codes = (
        "1", "007", "1.5", ".5", "1.", "1e5", "1E+5", "1x", "1e", "1e5x", "1..2", ".1x", "x", ".",
        ".a", "(1)", '("x")', "'1'", "' 1 '", "'x'", "'-1'", "2e999999999", "2e9999999999", "1a.2",
        "1_", "1?",
    )
    for h in (
        "raise error ", "raise failure ", "raise syntax ", "raise halt ", "throw error ",
        "throw failure ", "throw syntax ", "do; catch error ", "do; catch failure ",
        "do; catch syntax ", "numeric digits ", "numeric fuzz ", "trace ", "use arg a = ",
        "parse arg a =", "parse arg a ", "do ", "exit ", "a.", "a.1",
    ):
        for s in ("", "+", "-", "- ", "--", "+ +", "\\"):
            for n in codes:
                yield h + s + n + ("; end" if h[:2] == "do" else "")


@family("translate")
def names_and_lists():
    pieces = (
        "a", "a.", "a.b", "1", ".a", ".", "(a)", "(a.)", "(1)", "(", "()", ")", ",", "'x'", "+",
    )
    for h in (
        "drop ", "expose ", "procedure expose ", "nop; expose ", "lab: procedure expose ",
        "lab: expose ",
    ):
        yield from sequences(h, pieces, 0, 3)


@family("translate")
def trace_and_numeric():
    for w in words("aAcCeEfFiIlLnNoOrRx?!1", 1, 2):
        s = "".join(w)
        yield f"trace '{s}'"
        yield f"::options trace '{s}'"
        if "?" not in s and "!" not in s:
            yield f"trace {s}"
        yield f"trace ?{s}"
        yield f"trace ??{s}"
    for s in (
        "all", "commands", "error", "failure", "intermediates", "labels", "normal", "off",
        "results", "?all", "?", "??", "???r", "-1", "+1", "- 1", "+ 5", "-0", "1", "999999999",
        "1000000000", "12345678901", "-1.5", "1.0", "1e2", "-a", "+a", "-", "+", "- - 1", "value",
        "value a", "value ?r", "value '?r'", "(a)", "a b", "'?'", "''", "'1'", "'-1'", "' 1'",
        "'r '", "' r'", "r.", ".r", "1 2", "-1 2", "'r' x",
    ):
        yield f"trace {s}"
    for k in ("digits", "fuzz", "form"):
        for s in (
            "", "1", "a", "(a)", "value a", "value", "scientific", "engineering", "scientific x",
            "engineering 1", "foo", "'scientific'", "()", "1 + 1", "+", "(a) b",
        ):
            yield f"numeric {k} {s}"


@family("translate")
def guard_and_expose():
    heads = (
        "", "expose a\n", "expose a b.\n", "expose (a)\n", "use local\n", "use local c\n",
        "use local c.\n", "expose a b.c\n",
    )
    for h in heads:
        for s in (
            "on", "off", "", "foo", "1", "on when", "off when", "on when a", "on when b",
            "on when a = 1", "on when a > b", "on when b.", "on when b.1", "on when b.c",
            "on when self", "on when super", "on when rc", "on when result", "on when sigl",
            "on when c", "on when c.1", "off when a", "on a", "on when a, a", "on when 1",
            "on when f(a)", "on when f(b)", 'on when "a"', "on when a.", "on when .a",
            "on when a~b", "on when (a)", "on when", "on when >a", "when a", '"on"', "on off",
        ):
            yield f"::method m\n{h}guard {s}"


# ---- structure ----
@family("translate")
def structure():
    clauses = (
        "if 1 then", "if 1", "then", "else", "nop", "do", "end", "select", "when 1 then",
        "otherwise", "lab:",
    )
    yield from line_sequences(clauses, 1, 5)


def line_sequences(clauses, lo, hi, head="", tail=""):
    for w in words(clauses, lo, hi):
        yield head + "\n".join(w) + tail


@family("translate")
def structure_handlers():
    clauses = (
        "do", "loop 2", "select", "when 1 then nop", "otherwise", "end", "catch syntax", "finally",
        "nop", "if 1 then", "lab:", "else",
    )
    yield from line_sequences(clauses, 1, 4)
    for h in ("do\n", "loop\n", "select\nwhen 1 then nop\n", "do label a\n"):
        yield from line_sequences(clauses, 1, 3, h, "\nend")


@family("translate")
def structure_one_line():
    clauses = (
        "if 1", "then", "else", "nop", "do", "end", "select", "when 1", "otherwise", ";", "a = 1",
        "x:",
    )
    for w in words(clauses, 1, 4):
        yield " ".join(w)
    for w in words(clauses, 1, 3):
        yield "if 1 then nop; " + " ".join(w)
    for w in words(clauses, 1, 3):
        yield "select; when 1 then nop; " + " ".join(w)
    for w in words(clauses, 1, 3):
        yield "select; when 1 then nop; " + " ".join(w) + "; end"
    for w in words(clauses, 1, 3):
        yield "do; " + " ".join(w) + "; end"


@family("translate")
def structure_names():
    openers = (
        "do", "do label a", "do a = 1 to 2", "do label a b = 1 to 2", "do a over x",
        "do label b a over x", "do with index a over x", "do label a with index b over x", "do 3",
        "do label a 3", "do while 1", "loop", "loop label a", "do counter a 3", "do label a.b",
        "do a. = 1", "do a.b = 1", "select\nwhen 1 then nop", "select label a\nwhen 1 then nop",
        "select label a\nwhen 1 then nop\notherwise", "select case 1\nwhen 1 then nop",
        "select label a case 1\nwhen 1 then nop",
    )
    for o in openers:
        for n in (
            "", "a", "b", "A", "a.", "a.b", "1", "'a'", "(a)", "a b", "a = 1", "+", ".a", ":",
            "a:",
        ):
            yield f"{o}\nend {n}"
        for i in openers:
            for x, y in (
                ("", ""), ("a", ""), ("", "a"), ("a", "a"), ("b", "a"), ("a", "b"), ("b", ""),
            ):
                yield f"{o}\n{i}\nend {x}\nend {y}"


@family("translate")
def leaving_finally():
    inner = (
        "return", "exit", "reply", "signal a", "signal on halt", "signal off halt",
        "signal value a", "call a", "raise halt", "raise halt return", "raise halt exit",
        "raise propagate", "throw halt", "forward", "forward continue", "leave", "iterate",
        "leave x", "iterate x", "leave y", "iterate y", 'interpret "return"', "nop", "procedure",
        "if 1 then return", "do; leave; end", "do 2; leave; end", "do 2; iterate; end",
        "do label y; leave y; end", "do label x; leave x; end", "do 2; leave x; end",
    )
    blocks = (
        "do", "do 2", "loop label x", "do label x", "do i = 1 to 2", "select\nwhen 1 then nop",
        "select label x\nwhen 1 then nop",
    )
    for b in blocks:
        for i in inner:
            yield f"{b}\nfinally\n{i}\nend"
            yield f"{b}\ncatch halt\n{i}\nend"
            yield f"{b}\ncatch halt\n{i}\nfinally\nnop\nend"
            yield (
                f"{b}\n{i}\nfinally\nnop\nend"
                if b[0] != "s"
                else f"{b}\notherwise\n{i}\nfinally\nnop\nend"
            )
            for c in ("do", "do label y", "do 2", "loop label x"):
                yield f"{b}\nfinally\n{c}\n{i}\nend\nend"
                yield f"{c}\n{b}\nfinally\n{i}\nend\nend"


# ---- directives ----
DIRECTIVES = "annotate attribute class constant method options requires resource routine".split()
DIRECTIVE_WORDS = """
    abstract all attribute class condition constant delegate digits end error experimental
    external failure form fuzz get guarded inherit library lostdigits metaclass method
    mixinclass namespace noprolog nostring notready novalue numeric package private prolog
    protected public routine set subclass syntax trace unguarded unprotected
""".split()
DIRECTIVE_OPERANDS = (
    "", "a", "1", ".a", ".", "'x'", '"a b"', "(1)", "()", "(", "+", "-", "-1", "+ 2", "- a", ",",
    ":", "a:b", "a:", "a: b", "::", "=", "a = 1", "a b", "9", "0", "'9'", "r",
)


@family("translate")
def directive_and_token():
    for d in DIRECTIVES + ["foo", ""]:
        for t in DIRECTIVE_OPERANDS:
            yield f"::{d} {t}"
            yield f"nop\n:: {d} {t}\n::end"
            for u in DIRECTIVE_OPERANDS:
                yield f"::{d} {t} {u}"
    for a in DIRECTIVE_OPERANDS:
        for b in ("::routine r", "::class c", "routine r", ": routine r"):
            yield f"{a}{b}"
            yield f"{a};{b}"


@family("translate")
def directive_and_word():
    for d in DIRECTIVES:
        for s in DIRECTIVE_WORDS:
            for t in DIRECTIVE_OPERANDS:
                yield f"::{d} {s} {t}"
                yield f"::{d} a {s} {t}"


@family("translate")
def directive_two_words():
    for d in DIRECTIVES:
        for s in DIRECTIVE_WORDS:
            for t in DIRECTIVE_WORDS:
                yield f"::{d} a {s} {t}"
                yield f"::{d} a {s} x {t} y"
                yield f"::{d} {s} {t} x"


@family("translate")
def member_options():
    options = (
        "class", "private", "public", "package", "protected", "unprotected", "guarded",
        "unguarded", "abstract", "attribute", "delegate a", "get", "set", "external 'LIBRARY zz'",
    )
    for d in ("method", "attribute"):
        for w in words(options, 0, 3):
            for b in ("", "\nnop"):
                yield "::class c\n::" + d + " m " + " ".join(w) + b


@family("translate")
def class_options():
    pieces = (
        "public", "private", "abstract", "subclass object", "mixinclass object", "metaclass class",
        "inherit a", "inherit a b", "subclass", "metaclass", "subclass n:o", "inherit n:o p",
        'subclass "Rexx:x"',
    )
    for w in words(pieces, 0, 4):
        yield "::class c " + " ".join(w)


@family("translate")
def external_strings():
    more = ("LIBRARY", "library", "REGISTERED", "Registered", "zz", "yy", "xx", " ", "\t", "")
    for d in (
        "::routine r external ", "::method m external ", "::method m attribute external ",
        "::attribute a external ", "::attribute a get external ", "::attribute a set external ",
    ):
        for w in words(("LIBRARY", "registered", "a", "b", " ", "\t"), 0, 3):
            yield d + "'" + " ".join(w) + "'"
        for w in words(more, 1, 2):
            yield d + "'" + "".join(w) + "'\nnop"


@family("translate")
def option_values():
    for k in ("digits", "fuzz"):
        for v in (
            "0", "1", "8", "9", "10", "'9'", "' 9 '", "'+9'", "'-1'", "'9.0'", "'9e0'", "9e0",
            "1e1", "999999999", "1000000000", "9.5", "a", "''", "18", "19", "99999999999999999999",
        ):
            yield f"::options {k} {v}"
            for k2 in ("digits", "fuzz"):
                for v2 in ("1", "8", "9", "10"):
                    yield f"::options {k} {v} {k2} {v2}"
                    yield f"::options {k} {v}\n::options {k2} {v2}"
    for k in ("all", "error", "failure", "lostdigits", "nostring", "notready", "novalue"):
        for v in ("syntax", "condition", "error", "foo", "'syntax'", "1", ""):
            yield f"::options {k} {v}"
            yield f"::options {k} {v} {k} {v}"


@family("translate")
def duplicates():
    directives = (
        "::class a", '::class "A"', "::method a", "::method a class", '::method "a" attribute',
        '::method "A="', '::method "a=" class', "::attribute a", "::attribute a get",
        "::attribute a set", "::attribute a class", "::attribute a set class", "::constant a 1",
        '::constant "a"', "::routine a", '::routine "A" public', "::resource a\n::END",
        '::resource "a" end x\nx', '::requires "a"', "::options digits 5",
        "::annotate class a b 1", "::annotate method a b 1", "::annotate attribute a b 1",
        "::annotate constant a b 1", "::annotate routine a b 1", "::annotate package b 1",
        "::constant a (1)",
    )
    for a in directives:
        for b in directives:
            yield f"{a}\n{b}"
            yield f"::class k\n{a}\n{b}"
            yield f"{a}\n::class k\n{b}"


@family("translate")
def bodies():
    heads = (
        "::class c", "::method m", "::method m abstract", "::method m attribute",
        "::method m attribute abstract", "::method m delegate a",
        "::method m delegate a attribute", "::method 3 attribute", "::method 3 attribute abstract",
        "::method m delegate 5", "::attribute a", "::attribute a get", "::attribute a set",
        "::attribute a get abstract", "::attribute a set delegate b",
        "::attribute a get delegate 5", "::attribute a delegate 5", "::attribute 3",
        '::attribute "a b" get', "::constant c 1", "::constant c", "::routine r",
        "::routine r public", "::options digits 5", '::requires "x"', "::resource x\n::END",
        "::annotate package a 1",
    )
    bodies = (
        "", "nop", "say )", "do", "end", "lab:", "lab: nop", "/* c */", "-- c", ";", 'say "a',
        "x = '1 2'x", "expose a", "nop\nexpose a", "lab:\nexpose a", "procedure", "reply",
        "forward", "guard on", "use local a", "::foo", "if 1 then", "return 1",
    )
    for p in ("", "::class k\n", "nop\n"):
        for h in heads:
            for b in bodies:
                yield f"{p}{h}\n{b}"
                yield f"{p}{h}; {b}"


@family("translate")
def resources():
    heads = (
        "::resource a", '::resource "a"', "::resource a end x", '::resource a end "x"',
        "::resource a end", "::resource a end x y", "::resource a foo", '::resource a end ""',
        "::resource a; nop", "::resource a -- c", "::resource a /* c */",
        '::resource a end "x" ; y', "::resource a,", "::resource a end,", "::resource",
        "::resource a end (x)", "::resource a end :: ", "lab: ::resource a", "nop; ::resource a",
        "::  resource a", "::resource a /* c",
    )
    bodies = (
        "", "::END", "::end", " ::END", "::ENDING", "x", "X", "xyz", "say 'open",
        "::routine r\nnop\n::END", "a\n\nb\n::END", "::END\nnop", "::END\n::routine r\nsay )",
        "x\n::routine r", "/*\n::END\n*/", "::END /*", "X\n::class c", ")\n::END\n)", "::END; nop",
    )
    for h in heads:
        for b in bodies:
            yield h + "\n" + b
        for b in bodies:
            yield h + ",\n" + b


@family("translate")
def labels_in_a_select():
    """A label between the WHENs, which counts for an IF without ELSE before it."""
    ends = ("nop", "do\nend", "select\nwhen 1 then nop\nend", "nop\nelse nop", "if 1 then nop")
    after = ("when 1 then nop", "otherwise", "else nop", "nop", "l2:", "")
    for w in words(("if 1 then ", "do\n", "otherwise\n", "nop; else if 1 then "), 0, 3):
        for end in ends:
            for label in ("lab:", "l1: l3:", "lab:\nl3:", "/* c */\nlab:", "lab: nop"):
                for next_clause in after:
                    body = f"when 1 then {''.join(w)}{end}\n{label}\n{next_clause}\nend"
                    yield f"select\n{body}"
                    yield f"select case 1\n{body}"
                    yield f"select\n{body}\nend"


# ---- errors one by one ----
@family("translate")
def collected():
    """Programs that no rule gives: one or more for each error that reading a program can raise."""
    for line in (CORPUS / "collected.txt").read_text(encoding="latin-1").splitlines():
        yield re.sub("%([0-9A-F]{2})", lambda code: chr(int(code[1], 16)), line)


# ---- random programs ----
@family("run")
def random_valid():
    for number in range(3000):
        yield random_programs.program(number)


@family("translate")
def random_damaged():
    for number in range(1000):
        text = random_programs.program(number)
        for variant in range(40):
            yield random_programs.damaged(text, number * 1000 + variant)


@family("order")
def random_expressions():
    for number in range(40000):
        yield random_programs.expression(number)


@family("order")
def random_expressions_damaged():
    for number in range(40000):
        yield random_programs.damaged(random_programs.expression(number), number)


@family("translate")
def random_nestings():
    for number in range(60000):
        yield random_programs.nesting(number)
