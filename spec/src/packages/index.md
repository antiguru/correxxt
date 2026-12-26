---
element: "Packages"
kind: chapter
deviations: [89]
---

# Packages

The pages of this chapter specify the class packages that come with the
interpreter for work with data: file formats, checksums and dates. The
packages that belong to a library, such as those of [the rxsock
library](../rxsock/index.md) and
[`rxregexp.cls`](../classes/regularexpression.md), are specified with it.

## Availability

r[pkg.index.available]
The classes and routines of a package are not provided from the start of a
program. A program makes the public ones available with a
[`::requires`](r:dir.requires.create) directive that names the package's file,
and they are its own from then on, as for any package it requires. The file is
part of every installation. The search looks in every other place first, so a
file of the same name in one of them, such as the program's own directory, is
loaded instead. A package of the installation that requires another one finds the
one that is installed with it, as the search begins in the directory of the
package that requires ([its rule](r:env.search.required)). In the second example
a file `mime.cls` stands beside the program, and `smtp.cls`, which requires
`mime.cls`, does not load it.

```rexx
say .LogicalWrapper~id
signal on syntax
interpret 'say .LogicalWrapper~of(2)'
syntax: say condition('o')~code
::requires "logicalwrapper.cls"
```

```output
LogicalWrapper
34.901
```

```rexx
call lineout 'mime.cls', 'say "the file beside the program"'
call lineout 'mime.cls'
smtp = .package~new('a3zqkreq', '::requires "smtp.cls"')
do package over smtp~importedPackages[1]~importedPackages
  if filespec('n', package~name) = 'mime.cls' then
    say package~publicClasses~isEmpty
end
call sysfiledelete 'mime.cls'
```

```output
0
```

r[pkg.index.public]
A page of this chapter names the public classes and routines of its package,
and the public methods of each class. A package may hold more than that, public
or not, and what more it holds is not part of this specification. Neither is
which of its methods are guarded.

```rexx
say .LogicalWrapper~package~publicClasses~allIndexes~makeString
::requires "logicalwrapper.cls"
```

```output
LOGICALWRAPPER
```

r[pkg.index.deviation.89]
The packages are written for correxxt, so a traceback that runs through one of
them names correxxt's line numbers and shows correxxt's text of those lines,
and an error that a package raises may be reported from another clause of it or
from the caller. The code of the error and every result match ooRexx, except
where a page of this chapter states a Deviation. The example is not run on
ooRexx.

```rexx
signal on syntax
say .LogicalWrapper~of(2)
syntax:
say (condition('o')~traceback~items > 1) condition('o')~code
::requires "logicalwrapper.cls"
```

```output alike
1 34.901
```
