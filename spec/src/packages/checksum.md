---
element: "Checksum"
kind: class
rexxref: "ooRexx Extensions Library Reference > Checksums (Package \"checksum.cls\")"
---

# Checksum

The package `checksum.cls` has one public class, `Checksum`. It reduces any
amount of data to a few characters, which are almost certain to be others when
the data changed by accident. The data can be a string, a file, a stream or a
collection of them, and can be given at once or bit by bit.

## Algorithms

r[pkg.checksum.algorithm]
`Checksum` itself computes nothing. For each algorithm there is a subclass,
which is not public. The class method `[]` answers the subclass of the algorithm
that its argument names, in any case, and the name as a message to `Checksum`
answers the same class. The class method `algorithms` answers an `Array` of the
names, in uppercase and sorted. An unknown name raises `SYNTAX 93.914` from `[]`
and `SYNTAX 97.1` as a message. So does a name as a message with arguments, or
to another class than `Checksum`, and so does the message `UNKNOWN` without an
argument.

```rexx
say .Checksum~algorithms~toString('L', ' ')
crc = .Checksum['crc32']
say crc~id crc~superclass~id (crc == .Checksum~crc32)
call try .Checksum, '[]', .Array~of('MD5')
call try .Checksum, 'MD5', .Array~new
call try .Checksum, 'CRC32', .Array~of('abc')
call try crc, 'CRC32', .Array~new
call try .Checksum, 'UNKNOWN', .Array~of('CRC32')
exit
try:
  signal on syntax
  say arg(1)~sendWith(arg(2), arg(3))
  return
syntax:
  say condition('o')~code
  return
::requires "checksum.cls"
```

```output
CRC32
CRC32 Checksum 1
93.914
97.1
97.1
97.1
97.1
```

r[pkg.checksum.crc32]
The one algorithm is `CRC32`, which most programs mean when they say CRC-32. Its
name in lists of such algorithms is CRC-32/ISO-HDLC. The checksum is eight
hexadecimal digits in uppercase, and that of no data is `00000000`.

```rexx
crc = .Checksum~crc32
say crc~for('123456789') crc~for('') crc~for
say crc~for('The quick brown fox jumps over the lazy dog')
say crc~for(xrange('00'x, 'ff'x)) crc~for(copies('abc', 100000))
::requires "checksum.cls"
```

```output
CBF43926 00000000 00000000
414FA339
29058C73 71E2A0AC
```

r[pkg.checksum.for]
The class method `for` answers the checksum of its arguments, as many as there
are, as if they were one string. The class method `new` answers an instance,
whose method `append` adds its arguments to the data and answers the instance.
`string` answers the checksum of the data so far, which is also what `say` and a
concatenation show for an instance, and `reset` starts again from no data. On
`Checksum` itself, or a subclass of it that has no algorithm, `for` and `new`
raise `SYNTAX 98.989`. A class derived from `CRC32` computes the same as
`CRC32`.

```rexx
sum = .Checksum~crc32~new
say sum
say sum~append('1234', '5')~append('6789') .Checksum~crc32~for('123', 456, '789')
copy = sum~copy
sum~reset
say sum copy
say .Checksum~crc32~subclass('Mine')~for('123456789')
signal on syntax
say .Checksum~for('123456789')
syntax: say condition('o')~code
::requires "checksum.cls"
```

```output
00000000
CBF43926 CBF43926
00000000 CBF43926
CBF43926
98.989
```

## The data

r[pkg.checksum.data]
A string stands for its characters, and so does a `MutableBuffer`. Where a
subclass of `String` has another `makeString` method, what that method answers
counts. A [`Stem`](r:class.stem.creation) stands for the items 1 to the value of
its item 0, an ordered collection for its items, passing over the positions of
an array that hold nothing, and any other object that is no collection for the
items of the array that its `makeArray` method answers. Each item is data as an
argument is, and may be a collection again. Where one item ends and the next
begins makes no difference.

```rexx
crc = .Checksum~crc32
list = .List~of('4', .MutableBuffer~new('56'))
say crc~for(.Array~of('123', , list), '789')
part.0 = 2
part.1 = '12345'
part.2 = '6789'
say crc~for(part.) crc~for(.Lines~new)
say crc~for('ab', 'c') crc~for('a', 'bc')
::requires "checksum.cls"
::class Lines
::method makeArray
  return .Array~of('1234', '56789')
```

```output
CBF43926
CBF43926 CBF43926
352441C2 352441C2
```

r[pkg.checksum.streams]
A [`File`](r:class.file.creation) stands for the characters of the file. A
[`Stream`](r:class.stream.creation) stands for its characters from its read position
to its end. It is opened where it is not open, and closed after it was read, so when
it is given again it is read from the beginning. One that is open and was read to
its end stands for no characters. For a `Monitor`, and an `InputStream` that is no
`Stream`, the data is what its method `charIn` answers for as long as its method
`chars` answers more than 0. A `Stream` that is open only for writing raises `SYNTAX
98.974`, as [it reads nothing](r:class.stream.deviation.55).

```rexx
name = 'checksum.dat'
file = .Stream~new(name)
file~~open('write replace')~~charOut('abc123456789')~close
crc = .Checksum~crc32
say crc~for(.File~new(name)) crc~for('abc123456789')
file~open('read')
file~charIn( , 3)
say crc~for(file) file~state crc~for(file)
file~open('read')
file~charIn( , 12)
file~charIn
say file~state crc~for(file)
call SysFileDelete name
::requires "checksum.cls"
```

```output
D7B75B0A D7B75B0A
CBF43926 UNKNOWN D7B75B0A
NOTREADY 00000000
```

r[pkg.checksum.errors]
An omitted argument raises `SYNTAX 93.903`. `SYNTAX 93.989` is for an object
that stands for no data: `.nil`, a collection without an order, such as a
`Directory`, an instance of `Checksum`, and any object that has none of the
methods above. `SYNTAX 93.988` is for a cycle: an array, for example, with
itself among its items. A stem without an item 0 raises `SYNTAX 98.998`, one
whose item 0 is no whole number, or a negative one, `SYNTAX 26.904`, and one
without one of the items `SYNTAX 40.924`, whatever the stem's default value is.
`SYNTAX 98.999` says that opening a file or stream failed, and `SYNTAX 98.974`
that reading it did. After an error, the checksum of the instance is what it was
before the call of `append`.

```rexx
loop = .Array~of('a')
loop~append(loop)
empty.1 = 'a'
bad.0 = -1
missing. = 'default'
missing.0 = 1
sum = .Checksum~crc32~new~append('123456789')
do data over .nil, .Directory~new, sum, .Object~new, loop, empty., bad., missing., .File~new('no such file')
  call try 'more', data
end
call try 'more', , 'more'
say sum
exit
try:
  signal on syntax
  sum~sendWith('append', arg(1, 'A'))
  return
syntax:
  call charOut , condition('o')~code' '
  return
::requires "checksum.cls"
```

```output
93.989 93.989 93.989 93.989 93.988 98.998 26.904 40.924 98.999 93.903 CBF43926
```
