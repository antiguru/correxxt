---
element: "SysFileDelete"
kind: function
syntax: "SysFileDelete(name)"
rexxref: "Rexx Utilities (RexxUtil) > SysFileDelete"
---

# SysFileDelete

SysFileDelete removes a file. It answers `0` when the file is gone and a
number that is not zero when it could not remove it. The name is read as
[the chapter page](index.md) says for every name.

## Arguments

r[util.sysfiledelete.args]
`name` is a required string. The count and the omission of the argument, and
an object in its place, follow [the argument rule](r:util.index.args): a call
with no argument raises `SYNTAX 88.901`, a second argument raises
`SYNTAX 88.922`, and `.nil` raises `SYNTAX 88.909`. A name that is the null
string names no file, so the call answers `2`.

```rexx
call try "SysFileDelete()"
call try "SysFileDelete('c1zqfdx', 'y')"
call try "SysFileDelete(.nil)"
call try "SysFileDelete('')"
call try "SysFileDelete(.mutablebuffer~new('c1zqfdnone'))"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
```

```output
88.901
88.922
88.909
2
2
```

## The result

r[util.sysfiledelete.answer]
When the name is that of a file that exists and the directory that holds it
may be changed, the file is removed and the call answers `0`. The name of a
symbolic link removes the link and leaves what it points to, whether that
exists or not and whether the program may write to it or not. A name of a
fifo is removed the same way.
The call removes one entry: a name with a `*` or a `?` in it is not a pattern.

```rexx
call lineout 'c1zqfdf', 'x'
call lineout 'c1zqfdf'
call lineout 'c1zqfdg', 'x'
call lineout 'c1zqfdg'
address system 'ln -s c1zqfdf c1zqfdl'
say SysFileDelete('c1zqfdl') SysIsFileLink('c1zqfdl') SysIsFile('c1zqfdf')
say (SysFileDelete('c1zqfd*') > 0) SysIsFile('c1zqfdf') SysIsFile('c1zqfdg')
say SysFileDelete('c1zqfdf') SysIsFile('c1zqfdf')
say SysFileDelete('c1zqfdg') SysFileExists('c1zqfdg')
```

```output
0 0 1
1 1 1
0 0
0 0
```

r[util.sysfiledelete.fail]
The call removes nothing and answers the system's error number when it cannot
remove the name: `2` when no entry has the name, including a name in a
directory that does not exist, `20` for a name under a file, `21` when the
name is that of a directory, `.` included (SysFileDelete does not remove a
directory), and `13` when the system refuses the removal, as it does for a
file in a directory that the program may not change and for a file that the
program may not write to. A name that is not a symbolic link is checked for
write permission before it is removed, and a failure of that check answers its
own number. A symbolic link is not checked and is removed, even one that
points to nothing or to a directory.

```rexx
call SysMkDir 'c1zqfdd'
call lineout 'c1zqfdd/in', 'x'
call lineout 'c1zqfdd/in'
address system 'ln -s c1zqfdnowhere c1zqfdl'
say SysFileDelete('c1zqfdnone') SysFileDelete('c1zqfdnone/in') SysFileDelete('c1zqfdd/in/x')
say SysFileDelete('c1zqfdl') SysIsFileLink('c1zqfdl')
say SysFileDelete('c1zqfdd') SysFileDelete('c1zqfdd/.') SysIsFileDirectory('c1zqfdd')
address system 'chmod 555 c1zqfdd'
say SysFileDelete('c1zqfdd/in') SysIsFile('c1zqfdd/in')
address system 'chmod 755 c1zqfdd'
say SysFileDelete('c1zqfdd/in') SysIsFile('c1zqfdd/in')
call lineout 'c1zqfdr', 'x'
call lineout 'c1zqfdr'
address system 'chmod 444 c1zqfdr; ln -s c1zqfdr c1zqfdk; ln -s c1zqfdd c1zqfdj'
say SysFileDelete('c1zqfdr') SysFileDelete('c1zqfdk') SysIsFile('c1zqfdr') SysFileDelete('c1zqfdj')
address system 'chmod 644 c1zqfdr'
call SysFileDelete 'c1zqfdr'
address system 'rm -f c1zqfdl'
call SysRmDir 'c1zqfdd'
```

```output
2 2 20
0 0
21 21 1
13 1
0 0
13 0 1 0
```
