---
element: "YAML"
kind: class
rexxref: "ooRexx Extensions Library Reference > YAML Support (Package \"yaml.cls\")"
deviations: [259, 260]
---

# YAML

`yaml.cls` reads [YAML 1.2](https://yaml.org/spec/1.2.2/) text into Rexx objects
and writes Rexx objects as YAML text. It also writes and reads an XML form of
the same data. An instance of the class `YAML` reads, and the class itself
writes. `YamlBoolean` and `YamlTagged` keep apart what YAML tells apart and a Rexx
string does not, `YamlError` describes a fault in a text, and `YamlEmitter`,
`YamlXmlEmitter` and `YamlXmlParser` are the parts that write YAML, write the XML
form and read it.

## Reading

r[pkg.yaml.read.nodes]
`parseString` takes a string, or an `Array` of lines, and answers the object that
its first document stands for. A mapping is a
[`Table`](r:class.table.creation) and a sequence an
[`Array`](r:class.array.creation), in block or flow style. A scalar in quotes, or
in a literal or folded block, is a string, and so is a plain scalar but for
[the values below](r:pkg.yaml.read.plain). For a key that is there twice the later
value counts. A text without a document is an empty
`Table`. An argument that is neither a
string nor an array raises `SYNTAX 93.961`.

```rexx
text = .Array~of('name: "Ada"', 'roles:', '  - author', '  - reader', -
  'size: {width: 3, height: 4}', 'about: |', '  Two', '  lines')
value = .Yaml~new~parseString(text)
say value~class~id value~items
say value['name'] value['roles']~class~id value['roles']~toString('L', ' ')
say value['size']['width'] * value['size']['height']
say value['about']~makeArray~toString('L', '/')
say .Yaml~new~parseString('# nothing')~items .Yaml~new~parseString('{a: 1, a: 2}')['a']
signal on syntax
value = .Yaml~new~parseString(.Table~new)
syntax: say condition('o')~code
::requires "yaml.cls"
```

```output
Table 4
Ada Array author reader
12
Two/lines
0 2
93.961
```

r[pkg.yaml.read.plain]
A plain scalar that is no key is `.nil` for `null` and `~` and where there is
nothing at all. It is one of the two instances of `YamlBoolean`, a subclass of
[`LogicalWrapper`](r:pkg.logicalwrapper.instances), for `true`, `yes` and `on` and
for `false`, `no` and `off`. Each of these words counts in lower case, in uppercase,
and with only its first letter in uppercase. A Rexx number is its value, as adding 0
with enough digits for all of the scalar makes it, so `012` is 12, `1e3` is 1000 and
`1.10` stays as it is. Underscores between its digits are left out. `0x` with
hexadecimal digits and `0o` with octal digits, the letter in either case, are the
whole number they write. `.inf`, `-.inf` and `.nan`, in any case, are these strings
in lower case. Everything else is the string itself, a date, a time or a number with
a comma among them.

```rexx
do text over 'null', '~', '', 'yes', 'Off', 'TRUE', 'tRUE', 'NO'
  value = .Yaml~new~parseString('-' text)[1]
  if value == .nil then say '['text'] is .nil'
  else say '['text']' value value~class~id
end
line = ''
do text over '012', '+5', '1e3', '1.10', '-0.5', '1_000', '0x1F', '0o17', '0O17', -
    '.INF', '+.inf', '.NaN', '12:30', '2026-12-24', '1,000', '1.2.3'
  line = line .Yaml~new~parseString('-' text)[1]
end
say line~strip
::requires "yaml.cls"
```

```output
[null] is .nil
[~] is .nil
[] is .nil
[yes] 1 YamlBoolean
[Off] 0 YamlBoolean
[TRUE] 1 YamlBoolean
[tRUE] tRUE String
[NO] 0 YamlBoolean
12 5 1000 1.10 -0.5 1000 31 15 15 .inf .inf .nan 12:30 2026-12-24 1,000 1.2.3
```

r[pkg.yaml.read.keys]
A plain scalar that is a key is the string that is written, whatever it looks
like. A key with a question mark in front is read like a value, and can be a
collection. A lookup finds a collection only by the object itself.

```rexx
value = .Yaml~new~parseString('{012: a, ~: b, yes: c}')
say value['012'] value['~'] value['yes']
lines = .Array~of('? 012', ': a', '? [1, 2]', ': b')
value = .Yaml~new~parseString(lines)
say value[12]
do key over value
  if key~isA(.Array) then say key~toString('L', '+') value[key]
end
::requires "yaml.cls"
```

```output
a b c
a
1+2 b
```

r[pkg.yaml.read.all]
`parseAll` answers an `Array` with an object for each document of a text, one for
a text without any. `parseFrontMatter` takes a text whose first line is `---` and
reads the document between it and the next line that is `---` or `...`. The
answer is `.nil` where either line is missing. Blanks after the marks do not
count. `parseArray` is `parseString` for an `Array` alone, and any other argument
raises `SYNTAX 88.914`.

```rexx
lines = .Array~of('---', 'a: 1', '---', '- b', '...', '# end')
do value over .Yaml~new~parseAll(lines)
  say value~class~id value~items
end
say .Yaml~new~parseAll('')~items
say .Yaml~new~parseFrontMatter(lines)['a']
say (.Yaml~new~parseFrontMatter('a: 1') == .nil)
say (.Yaml~new~parseFrontMatter(.Array~of('---', 'a: 1')) == .nil)
say .Yaml~new~parseArray(.Array~of('- x'))[1]
signal on syntax
value = .Yaml~new~parseArray('- x')
syntax: say condition('o')~code
::requires "yaml.cls"
```

```output
Table 1
Array 1
1
1
1
1
x
88.914
```

r[pkg.yaml.read.errors]
A text that is no YAML raises `SYNTAX 88.941`. The condition's `ADDITIONAL` holds
five items: `YAML`, a message that ends with the line in parentheses, the number
of the line of the fault, `0`, and the text of that line. The line is where a flow
collection without an end begins, and for front matter it counts from the first
`---`. The message is not specified. An alias without an anchor before it, a tag
with a handle that no directive declares, and a plain scalar that begins with `@`
or a backquote are such faults.

```rexx
do text over 'a: b: c', '[1, 2', '- *x', '!e!x 1', '- @x', 'a: "b', '- %x'
  call try text
end
do lines over 'b: {c: 1,/  d: 2', 'k: A: B/z: 3', 'k: [1,, 2]/z: 3', 'k: "\q"/z: 3', -
    'b:/' || '09'x || 'c: 1', 'k: ''x/z: 2'''
  call try 'a: 1' || '0a'x || lines~changeStr('/', '0a'x)
end
signal on syntax
value = .Yaml~new~parseFrontMatter(.Array~of('---', 'x: 1', 'k: A: B', '---'))
syntax:
additional = condition('o')~additional
say additional~items additional[1] additional[3] additional[4] '['additional[5]']'
say additional[2]~right(8)
exit
try:
  signal on syntax name failed
  value = .Yaml~new~parseString(arg(1))
  say arg(1) 'is read'
  return
failed:
  say condition('o')~code 'in line' condition('o')~additional[3]':' condition('o')~additional[5]
  return
::requires "yaml.cls"
```

```output
88.941 in line 1: a: b: c
88.941 in line 1: [1, 2
88.941 in line 1: - *x
88.941 in line 1: !e!x 1
88.941 in line 1: - @x
88.941 in line 1: a: "b
88.941 in line 1: - %x
88.941 in line 2: b: {c: 1,
88.941 in line 2: k: A: B
88.941 in line 2: k: [1,, 2]
88.941 in line 2: k: "\q"
88.941 in line 3: 	c: 1
88.941 in line 3: z: 2'
5 YAML 3 0 [k: A: B]
(line 3)
```

r[pkg.yaml.read.escapes]
A text is a string of bytes, and a byte that is no part of an escape sequence or
of the syntax stands for itself, whatever encoding the text is in. In double
quotes, `\x` with two hexadecimal digits, `\u` with four and `\U` with eight stand
for the character of that number in UTF-8. Where the first argument of `new` is
`.false`, a `\u` or `\U` sequence stays as it is written.

```rexx
text = '["\x41\u00e9\t", "' || 'E9'x || '", ''\u00e9'']'
do item over .Yaml~new~parseString(text)
  say item~c2x
end
say .Yaml~new(.false)~parseString('"\u00e9\x41"')
::requires "yaml.cls"
```

```output
41C3A909
E9
5C7530306539
\u00e9A
```

## Anchors, merge keys, tags and directives

r[pkg.yaml.read.anchors]
An anchor can be in front of any node but an alias, and a tag before or after it. An
alias answers the object of the last anchor of its name, so a collection is
then in two places. The attribute `anchorMap` is an `IdentityTable` of the last
text read, from each object with an anchor to its name. `.nil` has no entry. A
scalar with an anchor has the class that it has without one.

```rexx
parser = .Yaml~new
lines = .Array~of('base: &b', '  size: 1', 'also: *b')
value = parser~parseString(lines)
value['also']['size'] = 2
say value['base']['size'] parser~anchorMap~class~id parser~anchorMap[value['base']]
do text over '- &a [x, y]', '- &a {k: 1}', '- &a !t [x]', '- !t &a [x]'
  value = parser~parseString(.Array~of(text, '- *a'))
  say value[1]~class~id (value[1] == value[2])
end
text = parser~parseString('&a x')
say text~class~id text~class~defaultName text~defaultName parser~anchorMap[text]
::requires "yaml.cls"
```

```output
2 IdentityTable b
Array 1
Table 1
Array 1
Array 1
String The String class a String a
```

r[pkg.yaml.read.merge]
The key `<<` gives a mapping the entries of the mapping that is its value, or of
each mapping in a sequence. An entry of its own counts more than a merged one. The
attribute `mergeSourceMap` is an `IdentityTable` from each such mapping to an
`Array` of the mappings merged into it.

```rexx
parser = .Yaml~new
lines = .Array~of('x: &x', '  a: 1', '  b: 1', 'y: &y', '  c: 2', 'z:', -
  '  <<: [*x, *y]', '  b: 3')
z = parser~parseString(lines)['z']
say z['a'] z['b'] z['c'] z~items parser~mergeSourceMap[z]~items
::requires "yaml.cls"
```

```output
1 3 2 3 2
```

r[pkg.yaml.read.tags]
The tags of the core schema for null, booleans, integers and floating-point
numbers read a plain scalar as one without a tag. Where the second argument of
`new` is `.true`, a node with a tag is an instance of `YamlTagged`, whose attribute
`tag` is the tag as it is written and whose attribute `value` is the object, and
which is the string of that object, or the null string for `.nil`, where a string
is needed. An assignment to `tag` or `value` raises `SYNTAX 97.1`.

```rexx
text = '[!!int 012, !shape {sides: 3}, !<tag:x.org,2026:y> "z"]'
value = .Yaml~new(, .true)~parseString(text)
do item over value
  say item~class~id item~tag item~value~class~id
end
say value[1]~value value[3]
say '['.YamlTagged~new('!x', .nil)']' .Yaml~new~parseString(text)[3]
signal on syntax
value[1]~value = 13
say value[1]
syntax: say condition('o')~code
::requires "yaml.cls"
```

```output
YAMLTAGGED !!int String
YAMLTAGGED !shape Table
YAMLTAGGED !<tag:x.org,2026:y> String
12 z
[] z
97.1
```

r[pkg.yaml.read.directives]
The attribute `directivesMap` is an `IdentityTable` from the object of each
document that has directives to a `Table`. That has the version of `%YAML` as
`yamlVersion`, and as `tagHandles` a `Table` from the handle of each `%TAG` to its
prefix. `resolveTagHandle` answers a tag whose handle is in such a table in its
full form, and any other tag as it is.

```rexx
parser = .Yaml~new(, .true)
lines = .Array~of('%YAML 1.2', '%TAG !e! tag:example.org,2026:', '---', '!e!x {a: 1}')
value = parser~parseString(lines)
directives = parser~directivesMap[value]
say directives['yamlVersion'] directives['tagHandles']['!e!']
say parser~resolveTagHandle(value~tag, directives['tagHandles'])
say parser~resolveTagHandle('!y', directives['tagHandles'])
::requires "yaml.cls"
```

```output
1.2 tag:example.org,2026:
!<tag:example.org,2026:x>
!y
```

r[pkg.yaml.deviation.259]
`yaml.cls` reads a text as the YAML 1.2.2 specification says where ooRexx's class
reads valid YAML as something else, and keeps every digit of a number. These are the
kinds of text that differ. A pair in a flow sequence, `[a: 1]`, is a mapping, and a
key without a value in a flow mapping, `{a, b: 1}`, has the value `.nil`. The lines of a folded block are
joined as the specification says also at its start and around lines that are
indented further. `!!str`, and any tag that is not of the core schema, leaves a
scalar the string that is written, and the tags of the core schema read a scalar in
quotes as well. Of several mappings that are merged, the first with a key counts, a
merge works in a flow mapping, and `"<<"` in quotes is an ordinary key. A number
longer than nine digits is not rounded, nor is a `0x` or `0o` number too long to
read. A document that is null is `.nil`, not an empty `Table`. Flow collections that are more than
255 deep raise `SYNTAX 88.941`, and ooRexx reads them. A text that is no YAML raises
`SYNTAX 88.941` also where ooRexx's class answers an object, such as what comes before
the fault. A tab
can be behind the question mark of a key, a comment behind a tab is a comment, a collection
can be a key without a question mark, and a byte order mark in front of a text is no
part of it. `\x` stands for the character of its number in UTF-8, and not for a byte.
A plain scalar in a flow collection can go on at the left edge, which the
specification and ooRexx's class refuse. A text that is not in UTF-8 and has,
as it is written or as an escape sequence that is decoded, a character of each of the 510 blocks of 256 in the planes 15 and 16 raises `SYNTAX
88.941`. In the XML form, `&#65;` is the character with that number, and an `&`
that begins no reference or entity of XML raises `SYNTAX 88.941`. The example is not
run on ooRexx.

```rexx
lines = .Array~of('a: &x {k: 1}', 'b: [p: 1, q]', 'c: !!str 012', -
  'd: !!int "012"', 'e: {<<: [{m: 1}, {m: 2}]}', 'f: 3.14159265358979', -
  'g: 0xFFFFFFFFFF', 'h: !mine 012', '"<<": {n: 1}')
value = .Yaml~new~parseString(lines)
say value['a']~class~id value['b'][1]~class~id value['b'][1]['p'] value['b'][2]
say value['c'] value['d'] value['e']['m'] value['f'] value['g'] value['h']
say value~hasIndex('n') value['<<']['n']
say (.Yaml~new~parseString('~') == .nil) .Yaml~new~parseAll(.Array~of('a', '---'))~items
say .Yaml~new~parseString(copies('[', 255) || copies(']', 255))~items
say .Yaml~new~parseString('"\xE9"')~c2x .Yaml~new~parseString(.Array~of('k: [a', 'b]'))['k'][1]
tab = '09'x
say .Yaml~new~parseString('{a:' || tab || '1' tab || '# c' || '0a'x || '}')['a']
do text over copies('[', 256) || copies(']', 256), 'a: 1' || '0a'x || '- b', '[a] b'
  call try text
end
exit
try:
  signal on syntax
  value = .Yaml~new~parseString(arg(1))
syntax:
  say condition('o')~code
  return
::requires "yaml.cls"
```

```output
Table Table 1 q
012 12 1 3.14159265358979 1099511627775 012
0 1
1 2
1
C3A9 a b
1
88.941
88.941
88.941
```

## Writing

r[pkg.yaml.write.values]
The class method `toYaml` takes an object and answers it as YAML text that ends with
a line feed. An ordered collection is a sequence of its items, and a map collection
or a set a mapping. `.nil` is `null`, and a `LogicalWrapper`, so a `YamlBoolean`, is
`true` or `false`, while a logical value that is a plain `1` or `0` is a number. The
class methods `true` and `false` answer the two `YamlBoolean`s and ignore arguments;
the method `makeYAML` of these answers the word. A Rexx number is written as it
stands, and a string that would be read as another value is in quotes. Any other
object is written as its string value. A `YamlTagged` is its value with its tag in
front.

```rexx
say .Yaml~toYaml(.Array~of(1, 1.50, .nil, .Yaml~true, 1 = 1, 'true', 'x y'))
value = .Table~new
value['list'] = .Queue~of('a', 'b')
call charOut , .Yaml~toYaml(value)
call charOut , .Yaml~toYaml(.YamlTagged~new('!x', 5))
call charOut , .Yaml~toYaml(.Array~new)
call charOut , .Yaml~toYaml('')
say .Yaml~false~makeYAML
::requires "yaml.cls"
```

```output
- 1
- 1.50
- null
- true
- 1
- 'true'
- x y

list: [a, b]
!x 5
[]
""
false
```

r[pkg.yaml.write.back]
What `toYaml` writes is read back by `parseString` as an equal object, with a number
as [its value](r:pkg.yaml.read.plain). The layout, the choice of quotes and blocks,
and the order of the entries of a mapping are not specified beyond that. The routine
`yaml.deepEqual` answers whether two objects are equal in this sense: `Table`s with
equal indexes and values, `Array`s with as many items, which are equal at the indexes
from 1 to that number,
`YamlTagged`s with the same tag and equal values, and any other two objects that are
equal with `==`. How long an array was made does not count. Nothing is equal to an
argument that is omitted, and a third one is ignored.

```rexx
text = 'two' || '0a'x || ' lines' || '0a'x
value = .Array~of(text, ' x ', '# no comment', 'a: b', '- c', '~', '''"\', '09'x, 007)
say yaml.deepEqual(.Yaml~new~parseString(.Yaml~toYaml(value)), value)
value[9] = 7
say yaml.deepEqual(.Yaml~new~parseString(.Yaml~toYaml(value)), value)
say yaml.deepEqual(.Table~of(('a', .Array~of(1))), .Table~of(('a', .Array~of(1))))
say yaml.deepEqual(.Array~of(1, 2), .Array~of(2, 1)) yaml.deepEqual('1', '1.0')
say yaml.deepEqual(.Array~new, .Array~new(3)) yaml.deepEqual(1, 1, 2) yaml.deepEqual()
say yaml.deepEqual(.Array~of('x', , , 'y'), .Array~of('x', , , 'z'))
square = .Array~new(2, 2)~~put(1, 1, 1)
signal on syntax
call yaml.deepEqual square, square
syntax: say condition('o')~code
::requires "yaml.cls"
```

```output
0
1
1
0 0
1 1 0
1
93.925
```

r[pkg.yaml.write.maps]
The second argument of `toYaml` is the number of blanks for each level of
indentation, 2 where it is left out. The three maps of a parser come after it,
`anchorMap`, `mergeSourceMap` and `directivesMap`, each of which may be left out or
`.nil`. With them the text has the anchors, aliases, merge keys and directives of
the text that was read.

```rexx
parser = .Yaml~new
lines = .Array~of('%YAML 1.2', '---', 'x: &x', '  a: 1', '  b: 2', 'y:', -
  '  <<: *x', '  b: 3')
value = parser~parseString(lines)
text = .Yaml~toYaml(value, 4, parser~anchorMap, parser~mergeSourceMap, -
  parser~directivesMap)
say text~startsWith('%YAML 1.2' || '0a'x || '---' || '0a'x)
say text~countStr('&x') text~countStr('<<: *x') text~countStr('a: 1')
say .Yaml~toYaml(value)~countStr('a: 1') .Yaml~toYaml(value)~pos('&')
::requires "yaml.cls"
```

```output
1
1 1 1
2 0
```

r[pkg.yaml.write.all]
`toYamlAll` writes each item of a collection as a document with `---` in front.
`toYamlArray` answers the lines of the text of `toYaml` in an `Array`. An instance
of `YamlEmitter`, which takes the indentation and the maps when it is made, writes
an object with its method `emit`. All of them take the arguments of `toYaml` after
the first.

```rexx
text = .Yaml~toYamlAll(.Array~of(1, .Array~of('a', 'b')))
say text~countStr('---') .Yaml~new~parseAll(text)~items
say .Yaml~toYamlArray(.Array~of('a', 'b'))~toString('L', '/')
call charOut , .YamlEmitter~new~emit('x')
::requires "yaml.cls"
```

```output
2 2
- a/- b
x
```

r[pkg.yaml.deviation.260]
`yaml.cls` writes a negative number plain, as every other number, where ooRexx's
class puts it in quotes, which other YAML readers take for a string. It also
writes a text that is read back as the same object where that of ooRexx's class
is not: `<<`, `...`, a text that ends with a colon, `0x1F` and `.INF` are in
quotes. A text that ends with a line feed is indented also where it is the whole
document. The anchor of an object with a tag is written, and a mapping whose
merged mappings have no anchor has their entries. A collection that is in more
than one place, or in itself, is written once and an alias stands for it
elsewhere, in the XML form too. If the anchor map has no name for it, or another
object of the document has that name, its anchor is `id001`, `id002` and so on.
ooRexx's class writes such a collection again for each place, and one that is in
itself raises `SYNTAX 11.1` there. An indentation that is not a positive whole
number raises `SYNTAX 88.905`. The example is not run on ooRexx.

```rexx
call charOut , .Yaml~toYaml(.Array~of(-3, '-.5', '<<', 'a:', '0x1F'))
do value over '<<', '...', 'a:', '0x1F', '.INF', -3
  if .Yaml~new~parseString(.Yaml~toYaml(value)) \== value then say value 'is lost'
end
parser = .Yaml~new
value = parser~parseString('- {<<: [{a: 1}], b: 2}')
text = .Yaml~toYaml(value, , parser~anchorMap, parser~mergeSourceMap)
say .Yaml~new~parseString(text)[1]['a']
item = .Array~of('a')
all = .Array~of(item, item)
all~append(all)
call charOut , .Yaml~toYaml(all)
text = .Yaml~yamlToXml(all)
say text~countStr('anchor="id001"') text~countStr('<alias')
do again over .Yaml~new~parseString(.Yaml~toYaml(all)), .Yaml~new~parseXml(text)
  say (again[1] == again[2]) (again[3] == again)
end
::requires "yaml.cls"
```

```output
- -3
- -.5
- '<<'
- 'a:'
- '0x1F'
1
&id001
- &id002
  - a
- *id002
- *id001
2 2
1 1
1 1
```

## Files

r[pkg.yaml.files]
`parseFile`, `parseAllFile`, `parseFrontMatterFile` and `parseXmlFile` read the
file they are given as the method without `File` in its name reads a string, and
`readFileLines` answers its lines in an `Array`. A file that cannot be opened
raises `SYNTAX 98.999`. `toYamlFile` and `yamlToXmlFile` write what `toYaml` and
`yamlToXml` answer to the file that their second argument names, in place of what
it held, and `toYamlFMFile` writes a line `---` before and after the text. They
answer nothing, and a file that cannot be written raises `SYNTAX 98.920`.

```rexx
file = 'data.yaml'
.Yaml~toYamlFile(.Array~of('a', 'b'), file)
say .Yaml~new~parseFile(file)~toString('L', '-')
.Yaml~toYamlFMFile(.Table~of(('title', 'x')), file)
say .Yaml~new~readFileLines(file)~toString('L', '/')
say .Yaml~new~parseFrontMatterFile(file)['title']
call SysFileDelete file
call try '.Yaml~new~parseFile("no such file")'
call try '.Yaml~toYamlFile(1, "no such directory/file")'
exit
try:
  signal on syntax
  interpret 'value =' arg(1)
  return
syntax:
  say condition('o')~code
  return
::requires "yaml.cls"
```

```output
a-b
---/title: x/---
x
98.999
98.920
```

## The XML form

> An installation has a schema for each kind of XML text, `yaml.xsd` and
> `yaml.dtd`, and `xmlToYaml.xsl`, a style sheet that turns either kind into YAML
> text.

r[pkg.yaml.xml.write]
`yamlToXml` answers an object as an XML text whose root is `yaml`, in the
namespace `urn:yaml:xml:1.0`, with one `document` that holds one element for the
value. That is a `mapping` with an `entry` for each index, which holds a `key` and
a `value`, a `sequence` with an `item` for each item, or a `scalar` whose `type` is
`str`, `int`, `float`, `bool` or `null`. A second argument of `dtd`, in any case,
writes a document type in place of the namespace, `xsd` is the default, and any
other raises `SYNTAX 88.916`. The anchor, directives and merge maps of a parser
come after it, in this order. With them an element has its anchor in the attribute
`anchor`, a place that an alias had is an `alias`, a merged mapping is a `merge`,
and the directives are the attribute `yaml-version` and an element
`tag-directive` for each handle. A `YamlTagged` has its tag in the attribute `tag`.

```rexx
parser = .Yaml~new(, .true)
lines = .Array~of('%TAG !e! tag:e.org:', '---', '- &a', '  "<": 1.5', -
  '- *a', '- !e!x 1', '- [~, yes]')
value = parser~parseString(lines)
call charOut , .Yaml~yamlToXml(value, , parser~anchorMap, parser~directivesMap)
call charOut , .Yaml~yamlToXml('x', 'DTD')
signal on syntax
say .Yaml~yamlToXml(5, 'xml')
syntax: say condition('o')~code
::requires "yaml.cls"
```

```output
<?xml version="1.0" encoding="UTF-8"?>
<yaml xmlns="urn:yaml:xml:1.0" version="1.2">
  <document>
    <tag-directive handle="!e!" prefix="tag:e.org:"/>
    <sequence>
      <item>
        <mapping anchor="a">
          <entry>
            <key>
              <scalar type="str">&lt;</scalar>
            </key>
            <value>
              <scalar type="float">1.5</scalar>
            </value>
          </entry>
        </mapping>
      </item>
      <item>
        <alias anchor="a"/>
      </item>
      <item>
        <scalar type="int" tag="!e!x">1</scalar>
      </item>
      <item>
        <sequence>
          <item>
            <scalar type="null"/>
          </item>
          <item>
            <scalar type="bool">true</scalar>
          </item>
        </sequence>
      </item>
    </sequence>
  </document>
</yaml>
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE yaml SYSTEM "yaml.dtd">
<yaml version="1.2">
  <document>
    <scalar type="str">x</scalar>
  </document>
</yaml>
88.916
```

r[pkg.yaml.xml.read]
The instance method `parseXml` reads such a text back into the object, and sets the
maps of the parser as reading a YAML text does. A `merge` can name a mapping that
comes later in the text. It is no reader for XML in general, and a text with other
elements raises `SYNTAX 88.941`. A `scalar` whose type is `int` or `float` and whose
text is no Rexx number raises `SYNTAX 41.1`, but `float` has `.inf`, `-.inf` and
`.nan` too. The class methods `true` and `false` of `Yaml` answer the two
`YamlBoolean`s and ignore arguments. `YamlXmlEmitter`, which takes the schema and the maps when it is made,
and `YamlXmlParser` do the same with their methods `emit` and `parse`. The attribute
`xmlAnchors` of `YamlXmlParser` is a `Table` from the name of each anchor to the
object.

```rexx
parser = .Yaml~new
lines = .Array~of('x: &x {}', 'y:', '  <<: *x', '  b: 3')
value = parser~parseString('[~, {a: [1, "2"]}, no]')
xml = .Yaml~yamlToXml(value)
say yaml.deepEqual(.Yaml~new~parseXml(xml), value)
xml = .YamlXmlEmitter~new('dtd')~emit(value)
say yaml.deepEqual(.YamlXmlParser~new~parse(xml), value)
say .Yaml~true('an argument') .Yaml~false(1)
do type over 'bool', 'int', 'float', 'str'
  text = '<yaml><document><sequence><item><scalar type="'type'">TRUE</scalar></item>' -
    || '<item><scalar type="'type'"/></item></sequence></document></yaml>'
  if 'int float'~wordPos(type) > 0 then text = text~changeStr('TRUE', 7)
  value = .Yaml~new~parseXml(text)
  say type '['value[1]'] ['value[2]']' value[1]~class~id
end
do text over '<other/>', xml~changeStr('>2<', '>x<')~changeStr('"str"', '"int"')
  call try text
end
exit
try:
  signal on syntax
  value = .Yaml~new~parseXml(arg(1))
syntax:
  say condition('o')~code
  return
::requires "yaml.cls"
```

```output
1
1
1 0
bool [1] [] YamlBoolean
int [7] [] String
float [7] [] String
str [TRUE] [] String
88.941
41.1
```
