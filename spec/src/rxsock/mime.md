---
element: "mimepart"
kind: class
---

# mimepart and mimemultipart

The classes of `mime.cls` build the text of a MIME message: a `mimepart` is one
part with its headers and its lines of content, and a `mimemultipart` joins
parts under one header. Neither sends anything; a program sends the text, for
instance with `smtp.cls` or over a [`StreamSocket`](streamsocket.md). The
classes are not preloaded. A program makes them available with
`::requires "mime.cls"`, and the file is part of every installation. Every
line these classes write ends in a carriage return and a line feed
(`'0d0a'x`).

## A part

r[rxsock.mime.part]
`.mimepart~new` takes one optional argument, the type of the part, and the type
is `text/plain` where it is left out. A part has the attributes `type`,
`encoding`, `id`, `description` and `disposition`, which a program reads and
sets; all but `type` start as the null string. Its `content` is the text that
`addContent` has added, and a program reads it but cannot set it: assigning it
raises `SYNTAX 97.1`. `addContent` takes one argument, which is required, and
appends it to the content as one line, with a carriage return and a line feed
after it. A line is stored as it is given, also one that is exactly `.`; the
SMTP client doubles every period that starts a line as it sends a message
([the SMTP rule](r:rxsock.smtp.lines)). `new` with more than one argument
raises `SYNTAX 93.902`, and `addContent` with none raises `SYNTAX 93.901`.

```rexx
p = .mimepart~new
say p~type '['p~encoding']' '['p~id']' '['p~description']' '['p~disposition']'
p~addContent('Dear all,')
p~addContent('.x')
p~addContent('.')
say p~content~changestr('0d0a'x, '|')
q = .mimepart~new('text/html')
say q~type
call try ".mimepart~new('a', 'b')"
call try "p~addContent()"
call try "p~content = 'x'"
exit
try: procedure expose p
  signal on syntax
  interpret arg(1)
  say 'done'
  return
syntax: say condition('o')~code
  return
::requires "mime.cls"
```

```output
text/plain [] [] [] []
Dear all,|.x|.|
text/html
93.902
93.901
97.1
```

r[rxsock.mime.part.string]
The `string` of a part is its text. It is the line `MIME-Version: 1.0`, then
`Content-Type:`, a blank and the type, then one line for each of the
`encoding`, `id`, `description` and `disposition` that is not the null string,
in that order, as `Content-Transfer-Encoding:`, `Content-ID:`,
`Content-Description:` and `Content-Disposition:` followed by a blank and the
value. An empty line follows, then the content, then one more empty line. Where
the type is the null string, the `Content-Type` line is left out.

```rexx
p = .mimepart~new
p~addContent('hello')
call show p~string
p~type = 'text/html; charset=utf-8'
p~encoding = '7bit'
p~id = '<part1@example.com>'
p~description = 'greeting'
p~disposition = 'inline'
call show p~string
p~type = ''
call show p~string
exit
show: procedure
  text = arg(1)
  do while text \== ''
    parse var text line '0d0a'x text
    say '>'line
  end
  return
::requires "mime.cls"
```

```output
>MIME-Version: 1.0
>Content-Type: text/plain
>
>hello
>
>MIME-Version: 1.0
>Content-Type: text/html; charset=utf-8
>Content-Transfer-Encoding: 7bit
>Content-ID: <part1@example.com>
>Content-Description: greeting
>Content-Disposition: inline
>
>hello
>
>MIME-Version: 1.0
>Content-Transfer-Encoding: 7bit
>Content-ID: <part1@example.com>
>Content-Description: greeting
>Content-Disposition: inline
>
>hello
>
```

r[rxsock.mime.headers]
The type, `encoding`, `id`, `description` and `disposition` of a part or of a
multipart are the values of headers. Setting one, or giving a type to `new`,
stores the string that the value's `string` method answers. A header may be
folded: a carriage return and a line feed before a blank or a tab continue it
on the next line, and such a value is stored and written as it is. Any other
carriage return or line feed in the value would start a header of its own, so
it raises `SYNTAX 88.940`, which names the attribute, and the attribute keeps
its value. `string` writes the stored values, also where a subclass has a method
of its own with the name of an attribute.

```rexx
p = .ownid~new('text/plain;' || '0d0a'x || ' charset=utf-8')
p~addContent('hello')
p~description = .mutablebuffer~new('greeting')
p~id = '<a@example.com>'
do value over .array~of('a' || '0a'x || ' b', 'a' || '0d0a'x || 'Bcc: x@example.com', -
    'a' || '0d0a'x, 'a' || '0d0a'x || ' ' || '0d0a'x || 'b', 'a' || '0d0d0a200a09'x)
  call set p, value
end
call set .mimemultipart~new, 'a' || '0d'x || 'b'
text = p~string
do while text \== ''
  parse var text line '0d0a'x text
  say '>'line
end
exit
set: procedure
  use arg part, value
  signal on syntax
  part~id = value
  say 'set'
  return
syntax:
  say condition('o')~code condition('a')[1] condition('a')[3]
  return
::requires "mime.cls"
::class ownid subclass mimepart
::method id
  return 'another'
```

```output
88.940 id '0A'X
88.940 id '0D'X
88.940 id '0D'X
88.940 id '0D'X
88.940 id '0D'X
88.940 id '0D'X
>MIME-Version: 1.0
>Content-Type: text/plain;
> charset=utf-8
>Content-ID: <a@example.com>
>Content-Description: greeting
>
>hello
>
```

## A multipart

r[rxsock.mime.multipart]
`.mimemultipart~new` takes an optional type, the whole content type, by
default `multipart/mixed` ([the rule below](r:rxsock.mime.multipart.type)),
and a second argument raises `SYNTAX 93.902`. A multipart has the same five
attributes as a part, with that type, and a list of parts that starts empty.
`addPart` takes one argument, which is required, and appends it to the list;
it takes any instance of `mimepart` or of a subclass of it, and anything else,
a `mimemultipart` included, raises `SYNTAX 93.948`. A `mimemultipart` is not a
`mimepart`. Both classes and every instance of them answer `crlf` with a
carriage return and a line feed.

```rexx
m = .mimemultipart~new
say m~type '['m~encoding']' '['m~id']' '['m~description']' '['m~disposition']'
m~addPart(.mimepart~new)
m~addPart(.note~new)
say m~isA(.mimepart)
say (.mimepart~crlf == '0d0a'x) (.mimemultipart~crlf == '0d0a'x) -
  (.mimepart~new~crlf == '0d0a'x) (m~crlf == '0d0a'x)
call try "m~addPart('text')"
call try "m~addPart(.mimemultipart~new)"
call try "m~addPart()"
call try ".mimemultipart~new('multipart/mixed', 'x')"
exit
try: procedure expose m
  signal on syntax
  interpret arg(1)
  say 'done'
  return
syntax: say condition('o')~code
  return
::requires "mime.cls"
::class note subclass mimepart
```

```output
multipart/mixed [] [] [] []
0
1 1 1 1
93.948
93.948
93.901
93.902
```

r[rxsock.mime.multipart.string]
The `string` of a multipart is its text. It starts with the line
`MIME-Version: 1.0`, then `Content-Type:`, a blank, the type and
`; boundary="`, the boundary and `"`, then the same header lines as a part for
the other four attributes, then an empty line. Unlike a part, a multipart
writes the `Content-Type` line also where its type is the null string. With no
part, the text ends there. Otherwise, for
each part in the order they were added, comes a line of `--` and the boundary,
then the part's own `string`, then a carriage return and a line feed, and the
text ends with a line of `--`, the boundary and `--`. The boundary is made of
letters, digits and `=` only, and each call of `string` makes it anew; the
example below replaces it with `B`.

```rexx
m = .mimemultipart~new
call show m~string
a = .mimepart~new; a~addContent('one')
b = .mimepart~new('text/html'); b~addContent('<b>two</b>')
m~addPart(a); m~addPart(b); m~addPart(.note~new)
m~description = 'both'
call show m~string
n = .mimemultipart~new
n~type = ''
call show n~string
first = boundary(m~string)
say (first \== boundary(m~string)) first~verify(xrange('A', 'Z') || xrange('a', 'z') || '0123456789=')
exit
boundary: procedure
  parse arg 'boundary="' b '"'
  return b
show: procedure
  text = arg(1)
  parse var text 'boundary="' b '"'
  if b \== '' then text = text~changestr(b, 'B')
  do while text \== ''
    parse var text line '0d0a'x text
    say '>'line
  end
  return
::requires "mime.cls"
::class note subclass mimepart
::method string
  return 'Written by note' || '0d0a'x
```

```output
>MIME-Version: 1.0
>Content-Type: multipart/mixed; boundary="B"
>
>MIME-Version: 1.0
>Content-Type: multipart/mixed; boundary="B"
>Content-Description: both
>
>--B
>MIME-Version: 1.0
>Content-Type: text/plain
>
>one
>
>
>--B
>MIME-Version: 1.0
>Content-Type: text/html
>
><b>two</b>
>
>
>--B
>Written by note
>
>--B--
>MIME-Version: 1.0
>Content-Type: ; boundary="B"
>
1 0
```

## A multipart of a given type

r[rxsock.mime.multipart.type]
`.mimemultipart~new` with a type makes a multipart of that type, as the rxsock
book says.

```rexx
signal on syntax
say .mimemultipart~new~type
say .mimemultipart~new('multipart/alternative')~type
exit
syntax: say condition('o')~code
::requires "mime.cls"
```

```output
multipart/mixed
multipart/alternative
```
