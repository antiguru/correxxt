---
element: "Experimental language features"
kind: chapter
deviations: [186]
---

# Experimental language features

An experimental feature is a part of the language that is still being
designed. A package opts in to it with `::OPTIONS EXPERIMENTAL` and a feature
name, and only a nightly build of interrexx accepts the option. A package that
does not opt in means what the rest of this book says, on every build. A
feature may change or be removed between any two versions, so the pages of this
chapter describe the current form and promise nothing beyond it.

The examples of this chapter run on a nightly build and are not compared with
ooRexx, which has no such features. The one page of the chapter is
[`UNICODE_LITERALS`](unicode-literals.md).

## The option

r[exp.index.option]
`EXPERIMENTAL` is an option of [`::OPTIONS`](r:dir.options.syntax) that takes
one name, a symbol, in any case. The name is that of a feature, and the
package then reads its text with the feature. A package enables several
features with several options, and naming one twice is not an error. The
option may stand in the same directive as other options, which it leaves as
they are.

```rexx
call try '::options experimental unicode_literals'
call try '::options Experimental UNICODE_literals experimental unicode_literals'
call try '::options experimental unicode_literals digits 12'
exit
try:
  src = .array~of('say c2x("e4"u) digits()', arg(1))
  p = .package~new('spec-exp-option', src)
  return
```

```output
C3A4 9
C3A4 9
C3A4 12
```

r[exp.index.fault]
A package that gives `EXPERIMENTAL` a name that is no feature, no name at all,
or a value that is not a symbol raises `SYNTAX 25.924`, the error of an
`::OPTIONS` word that is no option, as [the option rule](r:dir.options.syntax)
says. The fault is found when the program is read, so [as the read
rule](r:lex.index.read-first) says a program file with one writes nothing and
exits with 231. The first insert of the error is the symbol that is no feature,
as written in capitals, and `EXPERIMENTAL` when no name follows and when the
value is not a symbol.

```rexx
call try '::options experimental bogus'
call try '::options experimental'
call try '::options experimental "unicode_literals"'
call try '::options experimental 5'
call try '::options experimental unicode_literals bogus'
exit
try:
  signal on syntax name e
  src = .array~of('say "ran"', arg(1))
  p = .package~new('spec-exp-fault', src)
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code condition('o')~additional[1]
  return
```

```output
::options experimental bogus => 25.924 BOGUS
::options experimental => 25.924 EXPERIMENTAL
::options experimental "unicode_literals" => 25.924 EXPERIMENTAL
::options experimental 5 => 25.924 5
::options experimental unicode_literals bogus => 25.924 BOGUS
```

```rexx
say 'before'
::options experimental bogus
```

```output rc=231
```

r[exp.index.stable]
A stable build, which is what a release ships, does not accept the option: on
it `EXPERIMENTAL` is a word that is no option, whatever follows it, and
raises `SYNTAX 25.924` as [the fault rule](r:exp.index.fault) says, with
`EXPERIMENTAL` as the first insert. The message does not mention the nightly
build, and there is no instruction that tells a program to ask for one. So a
program that uses an experimental feature never runs on a stable build with
another meaning. Neither the environment, a command-line flag nor an interface
for embedding turns the features on in a stable build.

## The reach of a feature

r[exp.index.scope]
The features of a package apply to all its text, wherever the directive that
enables them stands, so that code before the directive is read with them. The
text of an `INTERPRET` that the package runs is read with the package's
features. They do not reach another package: a package that this one
requires, a package that calls this one, and a routine or method that
`.Routine~new` or `.Method~new` builds from a string are each read with only
the features that their own source enables.

```rexx
say c2x("e4"u)
interpret 'say c2x("e4"u)'
call helper
say .Routine~new('r', 'return "41"u')~call
f = 'spec-exp-scope.tmp'
call sysfiledelete f
call lineout f, '::routine lib public'
call lineout f, '  return "41"u'
call lineout f
src = .array~of('say lib()', '::requires "'f'"', -
  '::options experimental unicode_literals')
p = .package~new('spec-exp-scope-main', src)
call sysfiledelete f
::routine helper
  say c2x("e4"u)
::options experimental unicode_literals
```

```output
C3A4
C3A4
C3A4
41U
41U
```

## Deviations

r[exp.index.deviation.186]
On a nightly build, `::OPTIONS EXPERIMENTAL` with the name of a feature is
accepted, and the package means what the page of the feature says. ooRexx
raises `SYNTAX 25.924` for it. See
[the Deviation on `::OPTIONS`](r:dir.options.deviation.186).

```rexx
say c2x("e4"u)
::options experimental unicode_literals
```

```output
C3A4
```
