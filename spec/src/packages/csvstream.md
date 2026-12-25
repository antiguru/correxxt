---
element: "csvStream"
kind: class
rexxref: "ooRexx Extensions Library Reference > csvStream Class"
deviations: [261]
---

# csvStream

`csvStream.cls` reads and writes files of comma-separated values (CSV), one row
at a time. `csvStream` is a subclass of [`Stream`](r:class.stream.creation), so its
other methods work on the same file. A row is an `Array` of fields, and in a file
whose first row names the columns also a `Table` with the fields by name.

## The stream

r[pkg.csvstream.creation]
`new` takes the name of the file, as for a `Stream`, and whether the first row
of the file has the names of the columns. This header is there when the second
argument is `.true` or, in any case, an abbreviation of `HEADERS`, the empty
string among them. With any other string there is none.

```rexx
name = 'colours.csv'
file = .Stream~new(name)
file~~open('write replace')~~lineOut('colour,action')~~lineOut('red,stop')~close
do headers over .true, 'h', 'Headers', '', .false, 'no'
  csv = .csvStream~new(name, headers)
  csv~open('read')
  say '['headers']' csv~csvLineIn~toString('L', ' ') csv~class~superclass~id
  csv~close
end
call SysFileDelete name
::requires "csvStream.cls"
```

```output
[1] red stop Stream
[h] red stop Stream
[Headers] red stop Stream
[] red stop Stream
[0] colour action Stream
[no] colour action Stream
```

r[pkg.csvstream.open]
`open` takes the options of a stream's `open`, and `close` closes the file. Neither
answers anything, and `state` tells whether `open` worked. `csvLineIn` and
`csvLineOut` open a stream that is not open.

```rexx
csv = .csvStream~new('no such directory/file.csv')
csv~open('read')
say csv~state csv~description
name = 'open.csv'
csv = .csvStream~new(name)
say csv~state csv~csvLineOut(.Array~of('a', 1)) csv~state
csv~close
say csv~state csv~csvLineIn~toString('L', ' ')
csv~close
call SysFileDelete name
signal on syntax
say .csvStream~new(name)~close
syntax: say condition('o')~code
::requires "csvStream.cls"
```

```output
ERROR ERROR:2 No such file or directory
UNKNOWN 0 READY
UNKNOWN a 1
91.999
```

r[pkg.csvstream.settings]
`delimiter` is the character between two fields, a comma at first, and `qualifier`
the one around a field, a double quotation mark at first. `stripOption` says at
which end of each field `csvLineIn` removes the character `stripChar`, a blank at
first: `L` for the start, `T` for the end, `B` for both and `N`, the first value,
for neither. Only the first letter counts, in any case. Another option raises
`SYNTAX 40.904`. The names in a header are stripped like fields.

```rexx
name = 'settings.csv'
csv = .csvStream~new(name)
say csv~delimiter csv~qualifier csv~stripOption '['csv~stripChar']'
csv~delimiter = ';'
csv~qualifier = "'"
csv~open('write')
csv~csvLineOut(.Array~of('a;b', "it's", 'say "x"', '  c  ', 5))
csv~close
file = .Stream~new(name)
say file~lineIn
file~close
do option over 'N', 'L', 'trailing', 'Both'
  csv~stripOption = option
  csv~open('read')
  say '['csv~csvLineIn~toString('L', '][')']'
  csv~close
end
csv~stripChar = 'a'
csv~open('read')
say csv~csvLineIn[1]
csv~close
call SysFileDelete name
signal on syntax
csv~stripOption = 'X'
syntax: say condition('o')~code
::requires "csvStream.cls"
```

```output
, " N [ ]
'a;b';'it''s';'say "x"';'  c  ';5
[a;b][it's][say "x"][  c  ][5]
[a;b][it's][say "x"][c  ][5]
[a;b][it's][say "x"][  c][5]
[a;b][it's][say "x"][c][5]
;b
40.904
```

## Reading

r[pkg.csvstream.read.rows]
`csvLineIn` reads the next row and answers an `Array` with its fields. A field
that is in qualifiers can hold delimiters, line ends and, as two of them,
qualifiers. Blanks beside a delimiter belong to the field. A row that ends with a
delimiter has no field after it, an empty line is a row with an empty field, and
so is a row that is read after the end of the file, where the state is `NOTREADY`.
`rawText` is the text of the row, with a delimiter after it where the row has
neither a delimiter nor a qualifier.

```rexx
name = 'rows.csv'
file = .Stream~new(name)
file~open('write replace')
do line over 'a, b ,c', '"x,y","say ""hi""",', '1,,3', '', 'one', '"",""'
  file~lineOut(line)
end
file~close
csv = .csvStream~new(name)
csv~open('read')
do while csv~chars > 0
  row = csv~csvLineIn
  say row~items '['row~toString('L', '][')'] <'csv~rawText'>' csv~state
end
row = csv~csvLineIn
say row~items '['row~toString('L', '][')'] <'csv~rawText'>' csv~state
csv~close
call SysFileDelete name
::requires "csvStream.cls"
```

```output
3 [a][ b ][c] <a, b ,c> READY
2 [x,y][say "hi"] <"x,y","say ""hi""",> READY
3 [1][][3] <1,,3> READY
1 [] <,> READY
1 [one] <one,> READY
2 [][] <"",""> READY
1 [] <,> NOTREADY
```

r[pkg.csvstream.read.headers]
In a file with a header, `values` is after each `csvLineIn` a `Table` that has the
fields of the row by the names of their columns. A column that the row lacks is an
empty string, a field for which there is no column is only in the `Array`, and of
two columns with one name the later counts. `values` is `.nil` for a file without
a header. The first row that is read is the one after the header, or the header
itself where `skipHeaders` was `.false` when the file was opened.

```rexx
name = 'people.csv'
file = .Stream~new(name)
file~~open('write replace')~~lineOut('name,age')~~lineOut('Ada,36')
file~~lineOut('Bob')~~lineOut('Cy,7,x')~close
csv = .csvStream~new(name, .true)
do skip over .true, .false
  csv~skipHeaders = skip
  csv~open('read')
  do while csv~chars > 0
    row = csv~csvLineIn
    say row~items '['csv~values['name']'] ['csv~values['age']']' csv~values~items
  end
  csv~close
end
csv = .csvStream~new(name)
csv~open('read')
row = csv~csvLineIn
say csv~values
csv~close
call SysFileDelete name
::requires "csvStream.cls"
```

```output
2 [Ada] [36] 2
1 [Bob] [] 2
3 [Cy] [7] 2
2 [name] [age] 2
2 [Ada] [36] 2
1 [Bob] [] 2
3 [Cy] [7] 2
The NIL object
```

r[pkg.csvstream.read.lineend]
`lineEnd` is what `csvLineIn` puts between two lines of a field that has more than
one, at first `.endOfLine`. `rawText` has it too. It says nothing about what is
written.

```rexx
name = 'lines.csv'
file = .Stream~new(name)
file~~open('write replace')~~lineOut('"x')~~lineOut('y",2')~close
csv = .csvStream~new(name)
say (csv~lineEnd == .endOfLine)
csv~lineEnd = ' / '
csv~open('read')
say csv~csvLineIn[1]
say csv~rawText
csv~close
call SysFileDelete name
::requires "csvStream.cls"
```

```output
1
x / y
"x / y",2
```

r[pkg.csvstream.read.bom]
Where `skipBOM?` is `.true`, a UTF-8 byte order mark, `EFBBBF`, at the start of a
file is not part of its header. It is `.false` at first, and then the mark is the
start of the name of the first column.

```rexx
name = 'mark.csv'
file = .Stream~new(name)
file~~open('write replace')~~lineOut('EFBBBF'x'name,age')~~lineOut('Ada,36')~close
csv = .csvStream~new(name, .true)
say csv~skipBOM?
do skip over .false, .true
  csv~skipBOM? = skip
  csv~open('read')
  row = csv~csvLineIn
  say csv~headers~field(1)~name~c2x row[1]
  csv~close
end
call SysFileDelete name
::requires "csvStream.cls"
```

```output
0
EFBBBF6E616D65 Ada
6E616D65 Ada
```

r[pkg.csvstream.read.errors]
After a field that has a qualifier but does not begin with one, `state` is `ERROR`
and `description` says which field it was. `lastDataError`, `.nil` before, is what
`description` has after `ERROR:`. The field is what the text has. The
rows after it can be read, but the state stays `ERROR` and `lastDataError` as it
is, also when the stream is closed and opened again. An assignment to
`lastDataError` changes the description and not the state.
 How the rest of a text is read that is no CSV is not
specified.

```rexx
name = 'bad.csv'
file = .Stream~new(name)
file~~open('write replace')~~lineOut('5, "a" ,b')~~lineOut('c,d')~close
csv = .csvStream~new(name)
csv~open('read')
say csv~state csv~lastDataError
do 2
  say '['csv~csvLineIn~toString('L', '][')']' csv~state csv~description~left(6)
end
csv~close
csv~open('read')
say csv~state (csv~description == 'ERROR:'csv~lastDataError)
csv~lastDataError = 'seen'
say csv~state csv~description
csv~close
call SysFileDelete name
::requires "csvStream.cls"
```

```output
READY The NIL object
[5][ "a" ][b] ERROR ERROR:
[c][d] ERROR ERROR:
ERROR 1
ERROR ERROR:seen
```

## Writing

r[pkg.csvstream.write.rows]
`csvLineOut` writes a row and answers what `lineOut` answers. The items of an
`Array` are the fields, and so are the items of what any other object with a method
`makeArray` answers for it. An item that is missing or `.nil`, or the empty string,
is an empty field. A Rexx number is written as it is, without the blanks around it,
and everything else in qualifiers, with each qualifier in it twice. An object that
is no `Array` and has no `makeArray` raises `SYNTAX 93.953`, and one that answers an
empty `Array` `SYNTAX 97.1`. Without an argument `csvLineOut` closes the stream.

```rexx
name = 'rows.csv'
csv = .csvStream~new(name)
csv~open('write replace')
fields = .Array~of('red', '7', ' 1.50 ', '007', '-1e3', '', 'a "b" c', 'x,y')
fields[10] = '1,000'
fields[11] = .nil
fields[12] = '1' || .endOfLine || '2'
say csv~csvLineOut(fields)
csv~csvLineOut(.List~of('p', 2))
csv~csvLineOut('one' || .endOfLine || 'two')
do row over .Object~new, .nil, .Array~new
  call try row
end
csv~csvLineOut
say csv~state
file = .Stream~new(name)
do line over file
  say line
end
file~close
call SysFileDelete name
exit
try:
  signal on syntax
  csv~csvLineOut(arg(1))
  return
syntax:
  say condition('o')~code
  return
::requires "csvStream.cls"
```

```output
0
93.953
93.953
97.1
UNKNOWN
"red",7,1.50,007,-1e3,,"a ""b"" c","x,y",,"1,000",,"1
2"
"p",2
"one","two"
```

r[pkg.csvstream.write.deviation.261]
A value that is a field in qualifiers already, with each qualifier in it twice, is
written as it is, so its qualifiers are gone when it is read back. Any other value
that begins and ends with a qualifier is written like the rest. ooRexx writes both
without the closing qualifier and with a comma in its place, so that the rest of the
file becomes part of the field.

```rexx
name = 'quoted.csv'
csv = .csvStream~new(name)
csv~open('write replace')
csv~csvLineOut(.Array~of('"q"', '"a ""b"" c"', '""', '"a","b"', '"'))
csv~close
csv~open('read')
row = csv~csvLineIn
say csv~rawText
say '['row~toString('L', '][')']'
csv~close
call SysFileDelete name
::requires "csvStream.cls"
```

```output
"q","a ""b"" c","","""a"",""b""",""""
[q][a "b" c][]["a","b"]["]
```

r[pkg.csvstream.write.headers]
In a file with a header, the values of a `Table`, `Directory` or stem go to the
columns with the names of their indexes, and an index that is no column yet
becomes a new one at the end. The tail `0` of a stem does not count. The other
collections are written as an `Array`, whose items go to the columns by position,
also a stem in a file without a header, which is its tails. A column that has no
name yet is called `Field` with its number.

```rexx
name = 'columns.csv'
csv = .csvStream~new(name, .true)
csv~open('write replace')
csv~csvLineOut(.Table~of(('colour', 'red')))
csv~csvLineOut(.Directory~of(('size', 3)))
tails.0 = 1
tails.colour = 'blue'
csv~csvLineOut(tails.)
csv~csvLineOut(.Array~of('grey', 4, 5))
csv~close
call show
csv = .csvStream~new(name)
csv~open('write replace')
drop tails.
tails.0 = 1
csv~csvLineOut(tails.)
csv~close
call show
call SysFileDelete name
exit
show:
  file = .Stream~new(name)
  do line over file
    say line
  end
  file~close
  return
::requires "csvStream.cls"
```

```output
"colour","size","COLOUR"
"red"
,3
,,"blue"
"grey",4,"5"
0
```

r[pkg.csvstream.write.position]
`open` with `WRITE` or `BOTH` puts new rows after those in the file, and with
`REPLACE` the file is emptied first. A file with a header that is opened that way
or without options gets the header when it is closed, or when the stream object
is no longer used: the first row is then written again with every name in
qualifiers. One that is open for `READ` is not changed.

```rexx
name = 'append.csv'
file = .Stream~new(name)
file~~open('write replace')~~lineOut('a,b')~~lineOut('1,x')~close
do mode over 'read', 'both', 'write', 'write replace'
  csv = .csvStream~new(name, .true)
  csv~open(mode)
  if mode \== 'read' then csv~csvLineOut(.Array~of(2, 'y'))
  csv~close
  say mode':'
  file = .Stream~new(name)
  do line over file
    say ' ' line
  end
  file~close
end
call SysFileDelete name
::requires "csvStream.cls"
```

```output
read:
  a,b
  1,x
both:
  "a","b"
  1,x
  2,"y"
write:
  "a","b"
  1,x
  2,"y"
  2,"y"
write replace:
  "Field 1","Field 2"
  2,"y"
```

## Columns

r[pkg.csvstream.columns]
While a stream with a header is open, and after it was closed, `headers` has its
columns. `last` is their number and `field(n)` the column with a number, which
comes into being where there is none, with those before it. A number that is not
a positive whole number raises `SYNTAX 93.907`. The attribute `name` of a column can
be changed. When its attribute `literal` is `.true`, numbers and empty strings in
this column are written in qualifiers as well, but `.nil` is not. It becomes `.true`
when a field in qualifiers is read from the column, or a value that is neither a
number nor empty is written to it.

```rexx
name = 'fields.csv'
csv = .csvStream~new(name, .true)
csv~open('write replace')
csv~headers~field(2)~name = 'Height'
csv~headers~field(3)~literal = .true
say csv~headers~last csv~headers~field(1)~name csv~headers~field(3)~name
csv~csvLineOut(.Array~of(1, 2, 3))
csv~csvLineOut(.Array~of('one', 2, ''))
csv~csvLineOut(.Array~of(1, '', .nil))
say csv~headers~field(1)~literal
csv~close
file = .Stream~new(name)
do line over file
  say line
end
file~close
csv = .csvStream~new(name, .true)
csv~open('read')
row = csv~csvLineIn
say csv~headers~last csv~headers~field(3)~literal
csv~close
call SysFileDelete name
signal on syntax
say csv~headers~field(0)
syntax: say condition('o')~code
::requires "csvStream.cls"
```

```output
3 Field 1 Field 3
1
"Field 1","Height","Field 3"
1,2,"3"
"one",2,""
"1",,
3 1
93.907
```

r[pkg.csvstream.columns.copy]
`getHeaders` answers the columns of a stream, and `setHeaders` gives them to
another. As `open` reads the header anew, it is for a stream that is open. An
argument that is no such object raises `SYNTAX 93.948`.

```rexx
first = .csvStream~new('first.csv', .true)
first~open('write replace')
first~headers~field(1)~name = 'name'
first~headers~field(2)~name = 'zip'
first~headers~field(2)~literal = .true
second = .csvStream~new('second.csv', .true)
second~open('write replace')
second~setHeaders(first~getHeaders)
second~csvLineOut(.Table~of(('zip', '01234')))
second~close
first~close
file = .Stream~new('second.csv')
do line over file
  say line
end
file~close
call SysFileDelete 'first.csv'
call SysFileDelete 'second.csv'
signal on syntax
second~setHeaders('name')
syntax: say condition('o')~code
::requires "csvStream.cls"
```

```output
"name","zip"
,"01234"
93.948
```

## Deviations

r[pkg.csvstream.deviation.261]
What `csvLineOut` and the header write is CSV that `csvLineIn` and other programs
read, and valid CSV does not make the state `ERROR`. ooRexx writes a value that
begins and ends with a qualifier so that it cannot be [read
back](r:pkg.csvstream.write.deviation.261), and a qualifier in the name of a column
once, not twice. It writes a row right behind the last line of a file where that has
no line end, and loses the row where that line is the header. After a field with a
line end in it, its state is `ERROR`, though the field is right, and of a header
with a line end in a name it reads only the first line. A stream object that opens
its file again, or is closed a second time, writes the header again. With a header,
`close` and `csvLineOut` without an argument raise `SYNTAX 97.1` on a stream that was
never opened, and here they do nothing to it. Where a qualifier has no partner up to the
end of the file, the state is `ERROR` on both, but ooRexx's class drops the field,
or raises `SYNTAX 97.1` where the header begins with that qualifier, and here the
field has the rest of the file.

```rexx
name = 'deviation.csv'
file = .Stream~new(name)
file~~open('write replace')~~charOut('"size ""m""",b')~close
csv = .csvStream~new(name, .true)
csv~open('write')
csv~csvLineOut(.Array~of('"q"', 'one' || .endOfLine || 'two'))
csv~csvLineOut(.Array~of(1, 2))
csv~close
csv~open('read')
do while csv~chars > 0
  row = csv~csvLineIn
  say '['row[1]'] ['row[2]~makeArray~toString('L', '/')']' csv~state
end
say csv~headers~field(1)~name
csv~close
file~~open('write replace')~~charOut('a,1')~close
csv = .csvStream~new(name)
csv~csvLineOut(.Array~of('b', '"'))
csv~close
file~open('read')
say file~lineIn file~lineIn
file~close
file~~open('write replace')~~lineOut('a,"b')~close
csv~open('read')
say csv~csvLineIn[1] csv~state
csv~close
csv = .csvStream~new(name, .true)
csv~open('write replace')
csv~csvLineOut(.Table~of(('n', 1)))
csv~~close~close
file~open('read')
say file~makeArray~toString('L', '/')
file~close
call SysFileDelete name
csv = .csvStream~new(name, .true)
csv~csvLineOut
csv~close
say csv~state .File~new(name)~exists
::requires "csvStream.cls"
```

```output
[q] [one/two] READY
[1] [2] READY
size "m"
a,1 "b",""""
a ERROR
"n"/1
UNKNOWN 0
```

r[pkg.csvstream.read.bom.deviation.261]
With [`skipBOM?`](r:pkg.csvstream.read.bom) the byte order mark at the start of the
file is in no field of the first row and not in `rawText`, whether the file has a
header or not, and a header that `close` writes anew has it again before it. ooRexx
takes it off the names of the columns alone. There it is in the first field of a
file without a header and of a header that is read as a row, and `close` writes the
header without it (Deviation 261).

```rexx
name = 'mark.csv'
file = .Stream~new(name)
file~~open('write replace')~~lineOut('EFBBBF'x'name,age')~~lineOut('Ada,36')~close
csv = .csvStream~new(name)
csv~skipBOM? = .true
csv~open('read')
say csv~csvLineIn[1] csv~rawText
csv~close
csv = .csvStream~new(name, .true)
csv~skipBOM? = .true
csv~skipHeaders = .false
csv~open('both')
say csv~csvLineIn[1] csv~values['name']
csv~headers~field(2)~name = 'years'
csv~close
say file~lineIn~c2x
file~close
call SysFileDelete name
::requires "csvStream.cls"
```

```output
name name,age
name name
EFBBBF226E616D65222C22796561727322
```
