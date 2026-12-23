"""Random programs, made again from their number.

A program is grown from a grammar. In the text of a rule, `<rule>` is replaced by a random
alternative of that rule, or by what the method of that name answers. A blank stands for one that
counts, `^` for a place where one may stand or not, and `¶` for the end of a clause. How each of
them is written, such as with a tab, a comment or a continuation, is random too.

Alternatives stand on lines of their own. Those after a line `...` nest, and are left out once the
program is deep enough.
"""

import random
import re


class Random:
    """The numbers of a seed. Only `random()` is used of Python's generator, since that alone is
    promised to be the same in every version."""

    def __init__(self, seed):
        self.next = random.Random(seed).random

    def below(self, limit):
        return int(self.next() * limit)

    def choice(self, items):
        return items[self.below(len(items))]

    def chance(self, probability):
        return self.next() < probability


def rules(text):
    """The rules of a grammar: a name and a colon on a line, then its alternatives, indented."""
    found = {}
    for block in re.split(r"\n(?=\S)", text.strip("\n")):
        name, *lines = block.split("\n")
        alternatives = [line[4:] for line in lines if line.strip()]
        leaves = alternatives.index("...") if "..." in alternatives else len(alternatives)
        every = [line for line in alternatives if line != "..."]
        found[name.rstrip(":")] = (every[:leaves], every)
    return found


# Programs that translate and end by themselves. `n`, `m` and `w.` hold numbers.
PROGRAMS = rules(r"""
program:
    <start><trap><block><block>say n m a b c¶exit n // 5¶<functions>

start:
    n = 3; m = 4; w. = 2; o = .array~of('o1', 2)¶

trap:
    signal on syntax name oops¶
    nop¶

functions:
    oops: say 'oops' condition('o')~code; exit 9¶<function-body>

block:
    <instruction>
    <instruction><instruction>
    <instruction><instruction><instruction>
    push <expression>¶parse pull <name>¶<instruction>
    queue <expression>¶Parse Pull <name>¶

instruction:
    <name>^=^<expression>¶
    <name>^=^<expression>¶
    <say> <expression>¶
    <say> <expression>¶
    <number-name>^<update>^<number>¶
    <name>^||=^<string>¶
    drop <name> <name>¶
    parse <translation>var <name> <template>¶
    Parse <translation>value (<expression>) with <template>¶
    numeric <numeric>¶
    <call>
    <leave>
    nop¶
    o[1]^=^<expression>¶
    o[<number-name>]^||=^<string>¶
    o^<twiddle>^append(<expression>^)¶
    ...
    <if>
    <if>
    <if>
    <select>
    <select>
    <loop>
    <loop>
    <loop>
    <group>
    <interpret>
    do¶throw <raised>¶catch <caught>¶<fence><block><unfence>end¶

branch:
    <instruction>
    <instruction>
    <do>¶<block><end>¶

if:
    <if-word> <condition><then><branch>
    <if-word> <condition><then><branch>else<gap><branch>
    <if-word> <condition><then><branch>Else<gap><branch>
    <if-word> <condition>^,^<condition><then><branch>else<gap><branch>

then:
     then 
    ¶then 
    ¶THEN¶
     Then¶

gap:
     
     
    ¶

select:
    select¶<when><when>otherwise<gap><block><end>¶
    select label <new-group>¶<when>Otherwise<gap><block>end <this>¶<close>
    Select label <new-group> case <number>¶<when-case><when-case>otherwise<gap><block>end¶<close>
    select case <number>^¶<when-case>otherwise¶<end>¶

when:
    when <condition><then><branch>
    When <condition>^,^<condition><then><branch>

when-case:
    when <number><then><branch>
    when <number>^,^<number><then><branch>

loop:
    do <new-loop>^=^<first> <last><until>¶<block>end <this>¶<close>
    do <new-loop> =^<first> <last>¶<block>end¶<close>
    loop label <new-loop> k<this> =^<first> <last><until>¶<block>end <this>¶<close>
    do <new-loop> over <collection><until>¶<block>end <this>¶<close>
    loop with index i item k over .array~of('u', 7)¶<block>end¶
    do counter i 3¶<block>end¶
    do label <new-loop> counter i <count>¶<block>end <this>¶<close>
    do forever¶<fence><block><unfence>leave¶end¶
    Do <count>¶<block>end¶
    do label <new-loop> <count><until>¶<block>End <this>¶<close>

group:
    do¶<block>end¶
    do label <new-group>¶<block>end <this>¶<close>
    do¶<block>catch <caught>¶<fence><block><unfence>end¶
    do label <new-group>¶<block>finally<gap><fence><block><unfence>end <this>¶<close>
    do <count>¶<block>catch e^=^syntax 42.3¶<fence><block>finally¶<block><unfence>end¶

first:
    1
    0
    -1
    (1)

last:
    to 3
    to (2)
    to 5 by 2
    for 2
    by -1 to -2
    for 3 by 3

count:
    2
    (1 + 1)
    0

until:
    
    
    
     while <condition>
     until <condition>

collection:
    (1, 2, 3)
    .array~of('p', 'q')
    (n, m)

raised:
    syntax 40.900 array^(<string>^)
    user u1 description (<string>)

caught:
    any
    syntax^,^user u1
    e^=^any

numeric:
    digits 5
    digits (9)
    fuzz 0
    form engineering
    digits

translation:
    
    upper 
    caseless 
    Lower 

template:
    a b
    a . c
    a ',' b
    2 a 5 b
    a +2 b
    . s.1 (name) c
    a^,^b

say:
    say
    Say
    SAY

do:
    do
    DO

end:
    end
    End

if-word:
    if
    IF

update:
    +=
    -=
    *=

twiddle:
    ~
    ~~

name:
    a
    b
    c
    x1
    name
    s.1
    s.a
    t.b.c
    val_2
    q?
    to
    by
    say
    value
    i!
    with

number-name:
    n
    m

number:
    0
    1
    2
    3
    7
    10
    12
    .5
    1.50
    2e1
    1E+2
    007
    '4'
    "5"
    '33'x
    '00110110'b
    <number-name>
    <number-name>
    w.1
    w.n
    ...
    (^<number>^<sum>^<number>^)
    (^<number>^<sum>^<number>^)
    (^<number>^<sum>^<number>^)
    (<number>^<quotient>^<divisor>)
    (<number>^<quotient>^<divisor>)
    <sign>^(<number>)
    length(^<string>^)
    LENGTH(<string>)
    max(<number>^,^<number>)
    <string>^~^length
    <string>~'LENGTH'
    (<number>)

sum:
    +
    -
    *

quotient:
    %
    //
    /

divisor:
    2
    3
    5
    8

sign:
    -
    +

string:
    <literal>
    <literal>
    <name>
    <name>
    ...
    (<string> <string>)
    (<string>^||^<string>)
    left(<string>^,^3)
    copies(<string>, 2)
    translate(<string>)
    strip(^<string>)
    (<string>)^~upper
    (<string>)^~substr(2, 1, "-")
    (<string>)~~reverse
    (<string>)~^word(1)
    <number>
    '41'x
    '4142 43'x
    '0100 0001'b
    1a
    .nosuch
    .
    (<string>)

condition:
    0
    1
    (1)
    '1'
    ...
    (<number>^<comparison>^<number>)
    (<number>^<comparison>^<number>)
    (<number>^<comparison>^<number>)
    (<string>^<strict>^<string>)
    \^<condition>
    (<condition>^&^<condition>)
    (<condition>^|^<condition>)
    (<condition>^&&^<condition>)

comparison:
    =
    >
    <
    >=
    <=
    \=
    <>
    ><
    \>
    \<

strict:
    ==
    \==
    >>
    <<
    >>=
    <<=

expression:
    <string>
    <string>
    <number>
    <condition>
    <string> <string>
    <string>^||^<string>
    <number> <string>^||^<number>
""")

FUNCTION = """\
f1^:^procedure¶use arg a^,^b^=^5¶n = 1; m = 2; w. = 2; o = .array~of(1)¶<block>return a¶\
F2:¶procedure expose n s.¶parse arg a^,^b¶m = 1; w. = 2; o = .array~of(1)¶<block>\
return '<'a'>'¶\
::routine r1¶use strict arg a^,^...¶n = 1; m = 1; w. = 2; o = .array~of(1)¶<block>return n¶"""


class Grower:
    """Grows one text of a grammar, and lays it out."""

    def __init__(self, grammar, seed, depth):
        self.grammar = grammar
        self.random = Random(seed)
        self.room = depth
        # The groups and loops that an instruction can leave: the name, and whether it is a loop.
        # `None` hides those before it.
        self.open = []
        self.names = 0
        self.functions = True

    def grow(self, rule):
        method = getattr(self, "rule_" + rule.replace("-", "_"), None)
        if method:
            return method()
        leaves, every = self.grammar[rule]
        self.room -= 1
        text = self.random.choice(every if self.room > 0 else leaves)
        text = self.fill(text)
        self.room += 1
        return text

    def fill(self, text):
        return re.sub(r"<([a-z][a-z-]+)>", lambda rule: self.grow(rule[1]), text)

    def opened(self, prefix, is_loop):
        self.names += 1
        self.open.append((f"{prefix}{self.names}", is_loop))
        return self.open[-1][0]

    def rule_new_loop(self):
        return self.opened("i", True)

    def rule_new_group(self):
        return self.opened("g", False)

    def rule_this(self):
        return self.open[-1][0]

    def rule_close(self):
        self.open.pop()
        return ""

    rule_unfence = rule_close

    def rule_fence(self):
        self.open.append(None)
        return ""

    def rule_leave(self):
        if not self.open or self.open[-1] is None:
            return "nop¶"
        name, is_loop = self.open[-1]
        word = self.random.choice(("leave", "iterate")) if is_loop else "leave"
        return f"if {self.grow('condition')} then {word} {name}¶"

    def rule_call(self):
        if not self.functions:
            return "nop¶"
        name = self.random.choice(("f1", "F2", "r1"))
        form = self.random.choice(("call {} {}^,^{}¶", "a = {}({}^,^{})¶"))
        return form.format(name, self.grow("string"), self.grow("number"))

    def rule_function_body(self):
        self.functions = False
        return self.fill(FUNCTION)

    def rule_interpret(self):
        kept, self.open = self.open, []
        text = self.lay_out(self.grow("instruction"), one_line=True).replace("'", "''")
        self.open = kept
        return f"interpret '{text}'¶"

    def rule_literal(self):
        pieces = ("a", "b", "Z", " ", "1", "\xc3\xa9", "/*", "--", ",", ";", '"', "'", "=", "x")
        quote = self.random.choice("'\"")
        text = "".join(self.random.choice(pieces) for _ in range(self.random.below(6)))
        return quote + text.replace(quote, quote * 2) + quote

    def lay_out(self, text, one_line=False):
        """`text` with its blanks and clause ends written out. An INTERPRET takes one line."""
        out = ""
        in_quotes = ""
        for piece in re.split(r"""([\^ ¶'"])""", text):
            if in_quotes or piece in ("'", '"'):
                if piece == in_quotes:
                    in_quotes = ""
                elif not in_quotes:
                    in_quotes = piece
                out += piece
            elif piece == "^":
                out += self.optional_blank(out, one_line)
            elif piece == " ":
                out += self.blank(one_line)
            elif piece == "¶":
                out += "; " if one_line else self.clause_end()
            else:
                out += piece
        return out

    def optional_blank(self, before, one_line):
        # Not where two characters would grow together to a comment, a continuation or an exponent.
        if one_line or not before or before[-1] in ";\n,-/*":
            return " "
        x = self.random.next()
        for limit, blank in ((0.45, ""), (0.85, " "), (0.9, "\t"), (0.95, "/* c */")):
            if x < limit:
                return blank
        return " ,\n "

    def blank(self, one_line):
        x = self.random.next()
        for limit, blank in ((0.8, " "), (0.87, "  "), (0.9, "\t "), (0.92, " /**/")):
            if x < limit:
                return blank
        if one_line:
            return " "
        return self.random.choice((" /* a \n b */ ", " ,\n", " -\n", ", -- c\n"))

    def clause_end(self):
        ends = ("\n", "\n", "\n", "\n", "; ", " ;\n", "\n\n", ' -- "c\n', " /* ' */\n", ";;\n")
        return self.random.choice(ends)


def program(number):
    """A program that translates, ends, and prints its variables."""
    grower = Grower(PROGRAMS, number, 9)
    return grower.lay_out(grower.grow("program"))


# Expressions whose variables hold objects that note every message they get, so that the order in
# which operators, calls and arguments happen can be seen.
EXPRESSIONS = rules(r"""
expression:
    <variable>
    ...
    <expression>^<operator>^<expression>
    <expression>^<operator>^<expression>
    <expression>^<operator>^<expression>
    <expression>^<operator>^<expression>
    <expression> <expression>
    <expression>/**/<expression>
    <prefix>^<expression>
    <prefix>^<expression>
    (^<expression>^)
    (^<expression>^)
    <function>(^<arguments>^)
    <expression>^<twiddle>^<message>
    <variable>^<twiddle>^<message>(^<arguments>^)
    <expression>~<message>(<arguments>)
    <expression>[^<arguments>]
    (<arguments>^,^<expression>)

arguments:
    
    <expression>
    <expression>
    <expression>^,^<expression>
    <expression>,^,<expression>
    ,^<expression>
    <expression>^,

variable:
    a
    b
    c
    d
    v1
    _x
    s.1
    s.a
    s.a.b
    s..a
    .e1
    .e2
    !q
    then
    to
    with

operator:
    +
    -
    *
    /
    %
    //
    **
    ||
    =
    \=
    <>
    ><
    ==
    \==
    >
    <
    >=
    <=
    \>
    \<
    >>
    <<
    >>=
    <<=
    \>>
    \<<
    &
    |
    &&

prefix:
    +
    -
    \

function:
    f
    g
    'F'
    "G"

twiddle:
    ~
    ~
    ~~

message:
    m
    n
    "M"
    'N'
""")


def expression(number):
    grower = Grower(EXPRESSIONS, number, 3 + number % 6)
    return grower.lay_out(grower.grow("expression"))


# Blocks in blocks, with labels and handlers between them. About one in four translates.
NESTINGS = rules(r"""
program:
    <instruction>¶<instruction>¶<odd>
    <instruction>¶<odd><instruction>¶
    <instruction>¶<label><instruction>¶

odd:
    
    
    end¶
    else nop¶
    when 1 then nop¶
    otherwise¶
    then nop¶
    <label>
    catch any¶
    finally¶
    ::routine r¶
    ::method m¶

label:
    lab:¶
    l1: l2:¶
    lab: 

instruction:
    nop
    a = 1
    call f
    lab: nop
    leave
    ...
    if 1<then><instruction>
    if 1<then><instruction>¶<odd>
    if 1<then><instruction>¶else <instruction>
    if 1<then><instruction>¶<label>else <instruction>
    <do>¶<body>end
    <do>¶<body>end x
    <do>¶<body>catch any¶<body>end
    <do>¶<body>finally <instruction>¶end
    <select>¶<when><when>end
    <select>¶<when><odd><when>otherwise <body>end
    <select>¶<when><label><when>otherwise¶<body>end
    <select>¶<odd><when><label>end

when:
    when 1<then><instruction>¶

body:
    
    <instruction>¶
    <instruction>¶<instruction>¶
    <instruction>¶<odd>
    <label>

then:
     then 
    ¶then¶
     then¶

do:
    do
    loop
    do i = 1 to 2
    do label x

select:
    select
    select label y
    select case 1
""")


def nesting(number):
    """Blocks in blocks, right or wrong. Only the ends of clauses vary in their layout."""
    grower = Grower(NESTINGS, number, 5)
    text = grower.grow("program")
    ends = ("\n", "\n", "\n", "; ", " ;\n", "\n\n")
    return re.sub("¶", lambda _: grower.random.choice(ends), text)


# What a damaged program gets put in.
STRAY = (
    "do end if then else select when otherwise loop to by for while until over forever with index "
    "item label counter case catch finally throw raise leave iterate nop say call signal on off "
    "value parse arg var upper procedure expose return exit numeric digits trace interpret "
    "address use strict local forward guard reply drop push queue options :: ::routine ::method "
    "::class ::end : ; , - -- /* */ ' \" ( ) [ ] ~ ~~ = == += \\ > < . .. ... 1 1e+ .5e 0x '1'x '2'b x b "
    "# | || & && ** //"
).split() + ["\n", "\t"]


def damaged(text, number):
    """`text`, or a piece of it, with a few words removed, doubled, moved or put in."""
    draw = Random(number)
    if draw.chance(0.5):
        start = draw.below(len(text))
        text = text[start : start + draw.choice((200, 600))]
    for _ in range(draw.choice((1, 1, 1, 2, 3))):
        tokens = re.findall(r"[A-Za-z0-9_.?!]+|\s+|.", text, re.DOTALL)
        if not tokens:
            break
        at = draw.below(len(tokens))
        change = draw.below(7)
        if change == 0:
            del tokens[at]
        elif change == 1:
            tokens.insert(at, tokens[at])
        elif change == 2:
            tokens.insert(at, draw.choice(STRAY))
        elif change == 3:
            tokens[at] = " " + draw.choice(STRAY) + " "
        elif change == 4:
            other = draw.below(len(tokens))
            tokens[at], tokens[other] = tokens[other], tokens[at]
        elif change == 5:
            del tokens[max(at, 4) :]
        else:
            del tokens[at : at + 1 + draw.below(5)]
        text = "".join(tokens)
    return text
