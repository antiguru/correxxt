---
element: "DateParser"
kind: class
rexxref: "ooRexx Extensions Library Reference > dateParser Class"
deviations: []
---

# DateParser

`dateparser.cls` turns strings of nearly any date and time format into
[`DateTime`](r:class.datetime.creation) objects, and such objects into strings.
A template describes the format. `DateParser` reads by one, `DateFormatter`
writes by one, and both take the names and separators from a `DateFormats`
object.

## Reading and writing

r[pkg.dateparser.parse]
The class method `parse` of `DateParser` takes a string, a template and, if
wanted, a `DateFormats` object, and answers the `DateTime` object that the
string stands for. The whole string has to follow the template. Where it doesn't,
`parse` raises `SYNTAX 88.933`. The first two arguments are required and have to
be strings, or have a string value (`SYNTAX 93.978`). A third one that is no
`DateFormats` object raises `SYNTAX 88.914`.

```rexx
say .DateParser~parse('24.12.2026 18:05', 'd.M.yyyy HH:mm')
say .DateParser~parse('Dec 24th, 2026', 'MMM ddddd, yyyy')
say .DateParser~parse('2026/359', 'yyyy/ddd')
call try '24.12.2026 and more', 'd.M.yyyy'
call try .nil, 'd.M.yyyy'
call try '24.12.2026', 'd.M.yyyy', 'German'
exit
try:
  signal on syntax
  say .DateParser~sendWith('parse', arg(1, 'A'))
  return
syntax: say condition('o')~code
  return
::requires "dateparser.cls"
```

```output
2026-12-24T18:05:00.000000
2026-12-24T00:00:00.000000
2026-12-25T00:00:00.000000
88.933
93.978
88.914
```

r[pkg.dateparser.format]
The class method `format` of `DateFormatter` takes a `DateTime` object, a
template and, if wanted, a `DateFormats` object, and answers the string. A first
argument that is no `DateTime` object raises `SYNTAX 88.914`, and the other two
are checked as those of `parse` are.

```rexx
date = .DateTime~fromIsoDate('2026-12-24T18:05:09.012345')
say .DateFormatter~format(date, 'DDD, d MMMM yyyy')
say .DateFormatter~format(date, 'yyMMdd-HHmmss')
say .DateFormatter~format(date, .DateFormats~civilTime)
signal on syntax
say .DateFormatter~format('2026-12-24', 'd.M.yyyy')
syntax: say condition('o')~code
::requires "dateparser.cls"
```

```output
Thursday, 24 December 2026
261224/180509
6:05pm
88.914
```

## Templates

r[pkg.dateparser.template]
A template is a sequence of parts, separators and other text. A part is one
letter, once or several times in a row: `y`, `M`, `d`, `D` or `w` for the date,
`h`, `H`, `t`, `m`, `s` or `f` for the time, and `z` for the offset. Its case and
the number of letters say what it means. `/` and `-` stand for the separator of
dates and `:` for that of times, as the `DateFormats` object has them. Text between two quotes, single or double, stands for
itself, with two quotes in a row for one of them, and so does every character
that is none of these. A run that is longer than its letter allows and a quote
that is not closed raise `SYNTAX 88.932`. When a string is read, the template is
used from left to right, so such a fault behind the point where the string
stops following it is not found.

```rexx
date = .DateTime~new(2026, 12, 24, 18, 5)
say .DateFormatter~format(date, "'day' d, 'it''s' ""o'clock"" h_mm (EU)")
call try 'format', .DateFormatter, date, 'yyyyy'
call try 'format', .DateFormatter, date, "d 'of"
call try 'parse', .DateParser, '24 x', "d 'of"
call try 'parse', .DateParser, 'x', "d 'of"
exit
try:
  signal on syntax
  say arg(2)~send(arg(1), arg(3), arg(4))
  return
syntax: say condition('o')~code
  return
::requires "dateparser.cls"
```

```output
day 24, it's o'clock 6_05 (EU)
88.932
88.932
88.932
88.933
```

r[pkg.dateparser.separators]
A date separator is written as the `DateFormats` object has it, whether the
template has `/` or `-`. When a string is read, the character of the template
is accepted in its place. A time separator has to be the one of the
`DateFormats` object. A quoted `/`, `-` or `:` is that character and nothing
else, which is how the ISO formats among the constants are written.

```rexx
formats = .DateFormats~new
formats~dateSeparator = '.'
formats~timeSeparator = 'h'
date = .DateTime~new(2026, 12, 24, 18, 5)
say .DateFormatter~format(date, "d/M-yyyy HH:mm '/-:'", formats)
do text over '24.12-2026 18h05', '24/12.2026 18h05', '24-12-2026 18h05', '24.12.2026 18:05'
  call try text
end
exit
try:
  signal on syntax
  say .DateParser~parse(arg(1), 'd/M-yyyy HH:mm', formats)
  return
syntax: say condition('o')~code
  return
::requires "dateparser.cls"
```

```output
24.12.2026 18h05 /-:
2026-12-24T18:05:00.000000
2026-12-24T18:05:00.000000
88.933
88.933
```

r[pkg.dateparser.days]
`d` is the day of the month and `dd` the same in two digits. `ddd` is the day of
the year and `dddd` the same in three digits. `ddddd` is the day of the month
with its ordinal suffix. `D` is the day of the week, from 1 for Monday to 7,
`DD` its short name and `DDD` its name. `w` is the number of the [ISO
week](r:class.datetime.isoweek), and `ww` the same in two digits.

```rexx
date = .DateTime~new(2026, 2, 3)
do template over 'd', 'dd', 'ddd', 'dddd', 'ddddd', 'D', 'DD', 'DDD', 'w', 'ww'
  say template~left(6) .DateFormatter~format(date, template)
end
::requires "dateparser.cls"
```

```output
d      3
dd     03
ddd    34
dddd   034
ddddd  3rd
D      2
DD     Tue
DDD    Tuesday
w      6
ww     06
```

r[pkg.dateparser.months]
`M` is the number of the month, `MM` the same in two digits, `MMM` its short name
and `MMMM` its name. `yyy` is the year, and `yyyy` the same in four digits. `y`
and `yy` are its last two digits, `y` without a leading zero. When they are read,
the year is the one with these digits from 50 years before the current year to 49
years after it.

```rexx
date = .DateTime~new(806, 2, 3)
do template over 'M', 'MM', 'MMM', 'MMMM', 'y', 'yy', 'yyy', 'yyyy'
  say template~left(6) .DateFormatter~format(date, template)
end
now = .DateTime~new~year
do year = now - 51 to now + 50 by 101
  say year - .DateParser~parse('1/1/'year~right(2), 'd/M/yy')~year
end
say now - 50 - .DateParser~parse('1/1/'right(now - 50, 2), 'd/M/yy')~year
say now + 49 - .DateParser~parse('1/1/'right(now + 49, 2), 'd/M/yy')~year
::requires "dateparser.cls"
```

```output
M      2
MM     02
MMM    Feb
MMMM   February
y      6
yy     06
yyy    806
yyyy   0806
-100
100
0
0
```

r[pkg.dateparser.times]
`hh` is the hour from 0 to 23, and `HH` the same in two digits. `h` is the hour
on a clock of 12 hours, and `H` the same in two digits. `t` is the short label of
the half of the day, such as `a` or `p`, and `tt` the longer one, such as `am` or
`pm`. `m` and `s` are the minute and the second, and `mm` and `ss` the same in
two digits. `f` to `ffffff` are the first one to six digits of the fraction of
the second, which is cut off and not rounded.

```rexx
date = .DateTime~new(2026, 2, 3, 0, 5, 9, 98765)
do template over 'h', 'H', 'hh', 'HH', 't', 'tt', 'm', 'mm', 's', 'ss', 'f', 'ff', 'ffffff'
  say template~left(6) .DateFormatter~format(date, template)
end
::requires "dateparser.cls"
```

```output
h      12
H      12
hh     0
HH     00
t      a
tt     am
m      5
mm     05
s      9
ss     09
f      0
ff     09
ffffff 098765
```

r[pkg.dateparser.offsets]
`z` is the offset from UTC in hours, with its sign, `zz` the same in two digits,
`zzz` in hours and minutes, and `zzzz` the same, separated as times are. An offset of zero is written `Z`. `z` and `zz` leave out the minutes of an
offset. When a string is read, `Z` in either form and a missing sign, which means
`+`, are accepted. An offset beyond 15 hours raises `SYNTAX 88.933`, and so does
any but `Z` for `zzzz` where the time separator is the null string.

```rexx
do offset over 330, -60, 0
  date = .DateTime~new(2026, 2, 3, 0, 0, 0, 0, offset)
  say .DateFormatter~format(date, 'z zz zzz zzzz')
end
say .DateParser~parse('18:05 +0530', 'HH:mm zzz')~utcIsoDate
say .DateParser~parse('18:05 2', 'HH:mm z')~utcIsoDate
say .DateParser~parse('18:05 Z', 'HH:mm zzzz')~utcIsoDate
formats = .DateFormats~new
formats~timeSeparator = ''
do text over '+0530', '+05:30', '+1501', 'Z'
  call try text, 'zzzz', .DateFormats~defaultDateProperties
  call try text, 'zzz', .DateFormats~defaultDateProperties
  call try text, 'zzzz', formats
end
exit
try:
  signal on syntax
  say arg(1)~left(6) arg(2)~left(4) .DateParser~sendWith('parse', arg(1, 'A'))~utcIsoDate
  return
syntax: say arg(1)~left(6) arg(2)~left(4) condition('o')~code
  return
::requires "dateparser.cls"
```

```output
+5 +05 +0530 +05:30
-1 -01 -0100 -01:00
Z Z Z Z
0001-01-01T18:05:00.000000+05:30
0001-01-01T18:05:00.000000+02:00
0001-01-01T18:05:00.000000Z
+0530  zzzz 88.933
+0530  zzz  0001-01-01T00:00:00.000000+05:30
+0530  zzzz 88.933
+05:30 zzzz 0001-01-01T00:00:00.000000+05:30
+05:30 zzz  88.933
+05:30 zzzz 88.933
+1501  zzzz 88.933
+1501  zzz  88.933
+1501  zzzz 88.933
Z      zzzz 0001-01-01T00:00:00.000000Z
Z      zzz  0001-01-01T00:00:00.000000Z
Z      zzzz 0001-01-01T00:00:00.000000Z
```

## How a string is read

r[pkg.dateparser.digits]
A number ends at the first character that is no digit, or before that once it has
all the digits that its part can have. That is two of them, but one for `D`, three
for the day of the year, four for the year and one for each letter of a fraction. A
part that writes a fixed number of digits needs that many here too, which lets
numbers follow each other directly. `hh` takes one digit or two. A number outside
its range raises `SYNTAX 88.933`.

```rexx
do pair over .Array~of('3/2/26|d/M/yyy', '20260203180509|yyyyMMddHHmmss', '3/2/2026|dd/MM/yyyy', -
    '1230|hmm', '123|hmm', '25:00|HH:mm', '13|h', '0|h', '7.5|s.fff', '7.500|s.fff')
  parse var pair text '|' template
  call try text, template
end
exit
try:
  signal on syntax
  say arg(1)~left(15) arg(2)~left(15) .DateParser~parse(arg(1), arg(2))
  return
syntax: say arg(1)~left(15) arg(2)~left(15) condition('o')~code
  return
::requires "dateparser.cls"
```

```output
3/2/26          d/M/yyy         0026-02-03T00:00:00.000000
20260203180509  yyyyMMddHHmmss  2026-02-03T18:05:09.000000
3/2/2026        dd/MM/yyyy      88.933
1230            hmm             0001-01-01T00:30:00.000000
123             hmm             88.933
25:00           HH:mm           88.933
13              h               88.933
0               h               88.933
7.5             s.fff           88.933
7.500           s.fff           0001-01-01T00:00:07.500000
```

r[pkg.dateparser.names]
A name or label is read in any mix of upper and lower case, while an ordinal
suffix and the text of the template have to be there as they are. The first name
of the list that the string goes on with counts, so a list in which a name begins
with an earlier one can't be read in full. The suffix has to be that of the day.

```rexx
say .DateParser~parse('THURSDAY, 24 december 2026', 'DDD, d MMMM yyyy')
formats = .DateFormats~new
formats~civilLabels = .Array~of('v', 'vm')
signal on syntax name label
say .DateParser~parse('6 vm', 'h tt', formats)
label: say condition('o')~code
signal on syntax name month
say .DateParser~parse('24 Dez 2026', 'd MMM yyyy')
month: say condition('o')~code
signal on syntax name suffix
say .DateParser~parse('Dec 24st, 2026', 'MMM ddddd, yyyy')
suffix: say condition('o')~code
::requires "dateparser.cls"
```

```output
2026-12-24T00:00:00.000000
88.933
88.933
88.933
```

r[pkg.dateparser.missing]
A part of the time that the template doesn't have is zero, and a missing offset
is that of the current time zone. If there is no part of the date at all, or nothing
but a weekday, the date is the first day of the year 1. Otherwise the current year is
used for a missing year. The day of the month needs the month and the other way
round, a week needs the year, and a year alone is no date. A week without a day
is its Monday. A label for the half of the day needs an hour. Where one of these
is missing, `parse` raises `SYNTAX 88.933`.

```rexx
say .DateParser~parse('18:05', 'HH:mm')
say .DateParser~parse('3/2', 'd/M')~year = .DateTime~new~year
say .DateParser~parse('2026 w9', "yyyy 'w'w")
do pair over .Array~of('3|d', 'Feb|MMM', '2026|yyyy', 'w9|"w"w', 'pm|tt')
  parse var pair text '|' template
  call try text, template
end
exit
try:
  signal on syntax
  say .DateParser~parse(arg(1), arg(2))
  return
syntax: say template~left(6) condition('o')~code
  return
::requires "dateparser.cls"
```

```output
0001-01-01T18:05:00.000000
1
2026-02-23T00:00:00.000000
d      88.933
MMM    88.933
yyyy   88.933
"w"w   88.933
tt     88.933
```

r[pkg.dateparser.repeated]
Parts that say the same thing twice have to agree, or `parse` raises `SYNTAX
88.933`. That holds for a part that is in the template more than once, in any of
its forms, and beside a date for the weekday, the week and the number of the day in the year. An hour is changed to the clock of 24 hours as soon as both it and the label
are read, and an hour that follows is compared with the result. An offset other
than zero can be read only once, even with the same value. With `am`, an hour from
12 on is refused, and with `pm` an hour from 12 on is taken as it is.

```rexx
do pair over .Array~of('Thu 24/12/2026|DD d/M/yyyy', 'Fri 24/12/2026|DD d/M/yyyy', -
    'w51 24/12/2026|"w"w d/M/yyyy', '6 pm 18|h tt HH', 'pm 6 18|tt h HH', '6 18 pm|h HH tt', '18 pm|HH tt', '18 am|HH tt', '12 am|h tt', -
    'Z Z|z z', 'Z +2|z z', '+2 +2|z z')
  parse var pair text '|' template
  call try text, template
end
exit
try:
  signal on syntax
  say arg(1)~left(15) arg(2)~left(15) .DateParser~parse(arg(1), arg(2))
  return
syntax: say arg(1)~left(15) arg(2)~left(15) condition('o')~code
  return
::requires "dateparser.cls"
```

```output
Thu 24/12/2026  DD d/M/yyyy     2026-12-24T00:00:00.000000
Fri 24/12/2026  DD d/M/yyyy     88.933
w51 24/12/2026  "w"w d/M/yyyy   88.933
6 pm 18         h tt HH         0001-01-01T18:00:00.000000
pm 6 18         tt h HH         0001-01-01T18:00:00.000000
6 18 pm         h HH tt         88.933
18 pm           HH tt           0001-01-01T18:00:00.000000
18 am           HH tt           88.933
12 am           h tt            0001-01-01T00:00:00.000000
Z Z             z z             0001-01-01T00:00:00.000000
Z +2            z z             88.933
+2 +2           z z             88.933
```

r[pkg.dateparser.nodate]
Not every date that follows the template is one of the calendar. A day of the
month that the month doesn't have raises `SYNTAX 40.19`. A day of the year or a
week that the year doesn't have raises `SYNTAX 88.933`, and a day of the last
week of the year 9999 that falls in the year after it raises `SYNTAX 88.907`.

```rexx
do pair over .Array~of('29/2/2026|d/M/yyyy', '29/2/2028|d/M/yyyy', '9999-366|yyyy-ddd', -
    '2025-53|yyyy-w', '2026-53|yyyy-w', '9999-52-6|yyyy-w-D')
  parse var pair text '|' template
  call try text, template
end
exit
try:
  signal on syntax
  say arg(1)~left(15) arg(2)~left(15) .DateParser~parse(arg(1), arg(2))
  return
syntax: say arg(1)~left(15) arg(2)~left(15) condition('o')~code
  return
::requires "dateparser.cls"
```

```output
29/2/2026       d/M/yyyy        40.19
29/2/2028       d/M/yyyy        2028-02-29T00:00:00.000000
9999-366        yyyy-ddd        88.933
2025-53         yyyy-w          88.933
2026-53         yyyy-w          2026-12-28T00:00:00.000000
9999-52-6       yyyy-w-D        88.907
```

## DateFormats

r[pkg.dateparser.formats]
A `DateFormats` object has the attributes `dayNames`, `dayAbbreviations`,
`monthNames`, `monthAbbreviations`, `civilLabels`, `civilShortLabels` and
`ordinalSuffixes`, each an ordered collection, and `dateSeparator` and
`timeSeparator`. Days begin with Monday, the labels are those of the morning and
of the afternoon, and there is a suffix for each of the 31 days. `new` takes no
arguments and answers an object with the default of each attribute, which are the
English names, `/` and `:`. The defaults are also constants of the class, with
`default` before the attribute's name, as in `defaultDayNames`. All objects have
the same default arrays, so a program sets an attribute to another array and
doesn't change the items of the one that is there. `defaultDateProperties` is the
object that is used where the third argument is omitted.

```rexx
german = .DateFormats~new
german~dayNames = .Array~of('Montag', 'Dienstag', 'Mittwoch', 'Donnerstag', 'Freitag', 'Samstag', 'Sonntag')
german~dateSeparator = '.'
german~ordinalSuffixes = .Array~new(31)~fill('.')
say .DateFormatter~format(.DateTime~new(2026, 12, 24), 'DDD, dd/MM/yyyy', german)
say .DateParser~parse('Freitag, 25.12.2026', 'DDD, dd/MM/yyyy', german)
say .DateFormatter~format(.DateTime~new(2026, 12, 24), 'ddddd MMMM', german)
say .DateFormats~new~monthNames == .DateFormats~defaultMonthNames
say .DateFormats~defaultDateSeparator .DateFormats~defaultTimeSeparator
::requires "dateparser.cls"
```

```output
Donnerstag, 24.12.2026
2026-12-25T00:00:00.000000
24. December
1
/ :
```

r[pkg.dateparser.constants]
The class has constants for common templates too: `normalDate`, `isoDate`,
`utcIsoDate`, `europeanDate`, `longEuropeanDate`, `orderedDate`,
`longOrderedDate`, `standardDate`, `usaDate`, `longUsaDate`, `civilTime`,
`normalTime`, `longTime`, `ordinalDate` and `weekNumberDate`. Those named as a
method of `DateTime` write what that method answers for a year of four digits.
Two are different: `standardDate` has date separators, and `ordinalDate` writes the
day without leading zeros.
`isoDateSeparator` is `-` and `isoTimeSeparator` is `:`, for programs that set the
separators to those of ISO 8601.

```rexx
date = .DateTime~new(2026, 2, 3, 4, 5, 6, 70089, 330)
do name over 'normalDate', 'isoDate', 'utcIsoDate', 'europeanDate', 'longEuropeanDate', 'orderedDate', -
    'longOrderedDate', 'standardDate', 'usaDate', 'longUsaDate', 'civilTime', 'normalTime', 'longTime', -
    'ordinalDate', 'weekNumberDate'
  template = .DateFormats~send(name)
  say name~left(17) template~left(42) .DateFormatter~format(date, template)
end
say .DateFormats~isoDateSeparator .DateFormats~isoTimeSeparator
::requires "dateparser.cls"
```

```output
normalDate        d MMM yyyy                                 3 Feb 2026
isoDate           yyyy'-'MM'-'dd'T'HH':'mm':'ss.ffffff       2026-02-03T04:05:06.070089
utcIsoDate        yyyy'-'MM'-'dd'T'HH':'mm':'ss.ffffffzzzz   2026-02-03T04:05:06.070089+05:30
europeanDate      dd/MM/yy                                   03/02/26
longEuropeanDate  dd/MM/yyyy                                 03/02/2026
orderedDate       yy/MM/dd                                   26/02/03
longOrderedDate   yyyy/MM/dd                                 2026/02/03
standardDate      yyyy/MM/dd                                 2026/02/03
usaDate           MM/dd/yy                                   02/03/26
longUsaDate       MM/dd/yyyy                                 02/03/2026
civilTime         h:mmtt                                     4:05am
normalTime        HH:mm:ss                                   04:05:06
longTime          HH:mm:ss.ffffff                            04:05:06.070089
ordinalDate       yyyy'-'ddd                                 2026-34
weekNumberDate    yyyy'-W'ww'-'D                             2026-W06-2
- :
```
