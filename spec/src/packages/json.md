---
element: "JSON"
kind: class
rexxref: "ooRexx Extensions Library Reference > JSON Class (Package \"json.cls\")"
---

# JSON

`json.cls` reads [JSON](https://www.rfc-editor.org/rfc/rfc8259) text into Rexx
objects and writes Rexx objects as JSON text. It also writes and reads an XML
form of the same data. The class `JSON` does both, `JsonString` and
`JSONBoolean` keep apart what JSON tells apart and a Rexx string does not, and
two routines are there for a class that writes itself.

The class methods `fromJSON`, `toJSON`, `fromJsonFile`, `toJsonFile`,
`jsonToXml` and `jsonToXmlFile` need no instance. `parseXml` and `parseXmlFile`
are instance methods, as `fromJSON` and `toJSON` are too.

## Reading

r[pkg.json.read.values]
`fromJSON` takes a string that is one JSON value, with blanks, tabs, carriage
returns and line feeds around and between its parts, and answers the object
that stands for the value. An array is an [`Array`](r:class.array.creation) of
its values. An object is a [`Directory`](r:class.directory.creation) with the
names of its members as indexes, and for a name that is there twice the later
value counts. A string is a `JsonString`, a subclass of `String`, and a number is
a string, exactly as the text writes it. `true` and `false` are the two
instances of `JSONBoolean`, a subclass of
[`LogicalWrapper`](r:pkg.logicalwrapper.instances), and `null` is `.nil`.

```rexx
value = .JSON~fromJSON('{"a": [1.50, 1E5, "1"], "b": true, "c": null, "b": false}')
say value~class~id value~items
say value['a']~class~id value['a']~toString('L', ' ')
do item over value['a']
  say item~class~id
end
say value['b']~class~id value['b'] value['b']~isA(.LogicalWrapper)
say (value['c'] == .nil)
say .JSON~new~fromJSON(' 7 ')
::requires "json.cls"
```

```output
Directory 3
Array 1.50 1E5 1
String
String
JsonString
JSONBoolean 0 1
1
7
```

r[pkg.json.read.escapes]
A JSON text is a string of bytes, and a byte in one of its strings stands for
itself, whatever encoding the text is in. The escape sequences `\"`, `\\`,
`\/`, `\b`, `\f`, `\n`, `\r` and `\t` stand for their character, and `\u00XX`
stands for the byte `XX`. A `\u` with any other four digits stays in the
string as the text writes it, since no single byte is that character. A UTF-8
byte order mark in front of the text is skipped.

```rexx
say .JSON~fromJSON('"\"\\\/\b\f\n\r\t"')~c2x
say .JSON~fromJSON('"\u0041\u00e9"')~c2x
say .JSON~fromJSON('"\u20ac"')
say .JSON~fromJSON('"' || 'E282AC'x || '"')~c2x
say .JSON~fromJSON('EFBBBF'x || '[1]')~items
::requires "json.cls"
```

```output
225C2F080C0A0D09
41E9
\u20ac
E282AC
1
```

r[pkg.json.read.errors]
A string that is no JSON text raises `SYNTAX 88.941`. That covers a text after
the value, a comma too many, a number that JSON does not write so, such as `01`,
`.5` or `+1`, a word in another case, such as `True`, an unknown escape
sequence, and a control character in a string that is not written as an escape
sequence. The condition's `ADDITIONAL` holds five items: `JSON`, a message, the
number of the line and of the column of the fault, both from 1, and the text of
that line. The message is not specified, and neither is which character of a
faulty part the column names. An argument that is no string raises
`SYNTAX 97.1`.

```rexx
do text over '', '[1,]', '[1] 2', '01', '.5', '+1', 'True', '"\q"', '"' || '09'x || '"', '{a: 1}'
  call try text
end
call try .Array~of('[1]')
signal on syntax
value = .JSON~fromJSON('[1,' || '0a'x || '  x]')
syntax:
additional = condition('o')~additional
say additional~items additional[1] additional[3] additional[4] '['additional[5]']'
exit
try:
  signal on syntax name failed
  say .JSON~fromJSON(arg(1))
  return
failed:
  say '['arg(1)~string']' condition('o')~code
  return
::requires "json.cls"
```

```output
[] 88.941
[[1,]] 88.941
[[1] 2] 88.941
[01] 88.941
[.5] 88.941
[+1] 88.941
[True] 88.941
["\q"] 88.941
["	"] 88.941
[{a: 1}] 88.941
[an Array] 97.1
5 JSON 2 3 [  x]]
```

## Writing

r[pkg.json.write.values]
`toJSON` takes an object and answers it as JSON text, without white space. `.nil` is
`null`. A string that is a Rexx number is a number, and any other string is a
string; a `JsonString` is always a string, whatever it holds. A `LogicalWrapper`,
and so a `JSONBoolean`, is `true` or `false`, while a logical value that is a plain
`1` or `0` is a number. The class methods `true` and `false` of `JSON` answer the
two `JSONBoolean`s and ignore arguments. An ordered collection is an array of its
items. A map collection is an object with a member for each index, in the order of
the string values of the indexes, and each of these is written as a string. Where not all indexes are strings, it is unspecified whether an object
is written or `SYNTAX 97.1` raised. Any other object
answers for itself: with its method `makeJSON`, whose answer is written as it is,
else with the array that `makeArray` answers, else with the string that `makeString`
or `string` answers.

```rexx
data = .Directory~new
data['none'] = .nil
data['list'] = .Array~of(1, '1x', .JsonString~new(1), 1 = 1, .JSON~true)
data['empty'] = .Queue~new
say .JSON~toJSON(data)
say .JSON~toJSON(.StringTable~of((10, 'b'), (9, 'a')))
say .JSON~toJSON(.Set~of('x'))
say .JSON~toJSON(.Point~new)
say .JSON~toJSON(.Array~of(.JSON~true(1), .JSON~false(1)))
say .JSON~new~toJSON('a')
::requires "json.cls"
::class Point
::method makeJSON
  return '{"x":0}'
```

```output
{"empty":[],"list":[1,"1x","1",1,true],"none":null}
{"10":"b","9":"a"}
{"x":"x"}
{"x":0}
[true,false]
"a"
```

r[pkg.json.write.numbers]
What `toJSON` writes for a Rexx number is always a number that JSON allows. A
number that JSON writes the same way is written as it stands. Any other is
written as the arithmetic of Rexx would, with as many digits as the string has
characters, so none is lost: without a plus sign, blanks and leading zeros, and
with a digit before the decimal point.

```rexx
do number over 7, -3, 1.50, '1E5', '1e-5', '1E+5', '-0', 1/3, 10**20
  call charOut , .JSON~toJSON(number)' '
end
say
do number over '.5', '-.5', '5.', '+3', '007', '-007', ' 3 ', '- 3', '+.5e3', '00.10'
  call charOut , .JSON~toJSON(number)' '
end
say
say .JSON~toJSON('012345678901234567890.5')
say .JSON~toJSON('0x1F') .JSON~toJSON('1e') .JSON~toJSON('') .JSON~toJSON('NaN')
::requires "json.cls"
```

```output
7 -3 1.50 1E5 1e-5 1E+5 -0 0.333333333 1E+20 
0.5 -0.5 5 3 7 -7 3 -3 500 0.10 
12345678901234567890.5
"0x1F" "1e" "" "NaN"
```

r[pkg.json.write.strings]
A string is written between quotes, with `"`, `\` and `/` after a backslash, and
a control character below the blank as the escape sequence JSON has for it. A
backslash that begins `\u` and four hexadecimal digits is written alone, so an
escape sequence that [reading](r:pkg.json.read.escapes) left as it was comes
back the same. Every other byte is written as it is.

```rexx
say .JSON~toJSON('a "quoted" a/b \ ' || '08090a0c0d01'x)
say .JSON~toJSON('\u20ac \u20 \x')
say .JSON~toJSON('E9'x)~c2x
say .JSON~toJSON(.JSON~fromJSON('["\u20ac","\u0001"]'))
::requires "json.cls"
```

```output
"a \"quoted\" a\/b \\ \b\t\n\f\r\u0001"
"\u20ac \\u20 \\x"
22E922
["\u20ac","\u0001"]
```

r[pkg.json.write.legible]
With a second argument of `1`, `toJSON` puts each item and member on a line of
its own, three blanks further in than what encloses it, and a blank after the
colon of a member. Line ends are the system's. An argument other than `1` or `0`
raises `SYNTAX 88.927`.

```rexx
data = .JSON~fromJSON('{"a":[1,{"b":2}],"c":[],"d":{}}')
say .JSON~toJSON(data, .true)
say .JSON~toJSON(data, .false)
signal on syntax
say .JSON~toJSON(data, 2)
syntax: say condition('o')~code
::requires "json.cls"
```

```output
{
   "a": [
      1,
      {
         "b": 2
      }
   ],
   "c": [],
   "d": {}
}
{"a":[1,{"b":2}],"c":[],"d":{}}
88.927
```

r[pkg.json.write.string]
The method `makeJSON` of a `JsonString` and of a `JSONBoolean` answers it as JSON
text. The routine `string2json` serves a `makeJSON` method of a program's own: it
appends a string to a `MutableBuffer` the way `toJSON` writes it, and always as a
string where its third argument is `1`. What it does in a program that has not used
the class `JSON` yet is unspecified. The routine `isJsonNumber` answers
whether its first argument is a number the way JSON writes one, whatever comes after
it, and `0` without an argument.

```rexx
say .JsonString~new('5')~makeJSON .JSON~true~makeJSON
say .JSON~toJSON(.Range~new('.5', 7))
say isJsonNumber('0.5') isJsonNumber('.5') isJsonNumber('-1e5') isJsonNumber('01')
say isJsonNumber() isJsonNumber(1, 2)
::requires "json.cls"
::class Range
::attribute low
::attribute high
::method init
  expose low high
  use strict arg low, high
::method makeJSON
  expose low high
  buffer = .MutableBuffer~new('{')
  call string2json buffer, 'low', .true
  buffer~append(':')
  call string2json buffer, low
  buffer~append(',"high":')
  call string2json buffer, high, .true
  return buffer~append('}')~string
```

```output
"5" true
{"low":0.5,"high":"7"}
1 0 1 0
0 1
```

## Files

r[pkg.json.files]
`toJsonFile` writes the text that `toJSON` answers to the file its first
argument names, in place of what the file held, and takes the object and the
choice of layout after it. `fromJsonFile` reads the file it is given as
`fromJSON` reads a string. Neither answers anything else, and neither adds a line
end.

```rexx
file = 'data.json'
.JSON~toJsonFile(file, .Array~of(1, 'x'))
say .Stream~new(file)~chars
say .JSON~fromJsonFile(file)~toString('L', '-')
.JSON~toJsonFile(file, 5)
say .JSON~fromJsonFile(file)
call SysFileDelete file
::requires "json.cls"
```

```output
7
1-x
5
```

## The XML form

> An installation has a schema for each kind of XML text, `json.xsd` and
> `json.dtd`, and `xmlToJson.xsl`, a style sheet that turns either kind into JSON
> text.

r[pkg.json.xml.write]
`jsonToXml` answers an object as an XML text whose root is `json`, in the
namespace `urn:json:xml:1.0`, with one element for the value: `null`,
`string`, `number`, `boolean`, `array` with an `item` for each item, or
`object` with an `entry` for each member, which holds its name in `n` and its
value in `value`. A second argument of `dtd`, in any case, writes a document
type in place of the namespace, `xsd` is the default, and any other raises
`SYNTAX 88.916`. A character that XML cannot hold, and a backslash, is written as
the JSON escape sequence for it. `jsonToXmlFile` writes the same text to the file
that its second argument names.

```rexx
xml = .JSON~jsonToXml(.JSON~fromJSON('{"a<b": [1, "x\\", null, true], "c": {}}'))
call charOut , xml
call charOut , .JSON~jsonToXml('5', 'DTD')
signal on syntax
say .JSON~jsonToXml(5, 'xml')
syntax: say condition('o')~code
::requires "json.cls"
```

```output
<?xml version="1.0" encoding="UTF-8"?>
<json xmlns="urn:json:xml:1.0">
  <object>
    <entry>
      <n>a&lt;b</n>
      <value>
        <array>
          <item>
            <number>1</number>
          </item>
          <item>
            <string>x\\</string>
          </item>
          <item>
            <null/>
          </item>
          <item>
            <boolean>true</boolean>
          </item>
        </array>
      </value>
    </entry>
    <entry>
      <n>c</n>
      <value>
        <object/>
      </value>
    </entry>
  </object>
</json>
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE json SYSTEM "json.dtd">
<json>
  <number>5</number>
</json>
88.916
```

r[pkg.json.xml.read]
The instance method `parseXml` takes such a text, or an `Array` of its lines,
and reads it back into the object, and `parseXmlFile` reads it from a file.
Neither is a reader for XML in general: they know the elements above, skip an
XML declaration, comments and a document type before the root, and ignore
attributes. An empty `<number>` is 0. A text with other elements raises `SYNTAX
88.941`, an argument that is neither a string nor an array `SYNTAX 93.961`, and
a file that cannot be opened raises `SYNTAX 98.999`.

```rexx
xml = .JSON~jsonToXml(.JSON~fromJSON('{"a<b": [1, "x\\", null, true]}'))
value = .JSON~new~parseXml(xml)
say .JSON~toJSON(value)
say .JSON~new~parseXml('<json><number/></json>')
do text over '<json><other/></json>', '<json/>', 'text', .nil
  call try text
end
signal on syntax
value = .JSON~new~parseXmlFile('no such file')
syntax: say condition('o')~code
exit
try:
  signal on syntax name failed
  value = .JSON~new~parseXml(arg(1))
  return
failed:
  say condition('o')~code
  return
::requires "json.cls"
```

```output
{"a<b":[1,"x\\",null,true]}
0
88.941
88.941
88.941
93.961
98.999
```
