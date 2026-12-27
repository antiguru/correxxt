# Files

`lineout(file, text)` writes a line to a file, and makes the file if there is none. `linein(file)`
reads the next line, and `lines(file)` says whether any are left. `lineout(file)` without a text
closes the file, after which reading starts at its first line.

Here the files live in the memory of this page. They last until the program ends, and nothing
reaches the disk of your computer. An installed interpreter runs the same program on real files.

```program
file = "/tmp/towns.txt"
call lineout file, "Bern 134"
call lineout file, "Basel 174"
call lineout file, "Chur 38"
call lineout file

total = 0
do while lines(file) > 0
  parse value linein(file) with town people
  say left(town, 8) right(people, 4)
  total = total + people
end
say left("total", 8) right(total, 4)
```

```output
Bern      134
Basel     174
Chur       38
total     346
```

## Task

Change the program so that it reads the file and writes the towns with more than 100 to a second
file, `/tmp/large.txt`. Close it, read it, and say each of its lines. That is all the program says.

## Hint

The loop that reads the first file holds a `CALL LINEOUT` to the second one after an `IF`. A second
loop reads the second file.

```answer
file = "/tmp/towns.txt"
call lineout file, "Bern 134"
call lineout file, "Basel 174"
call lineout file, "Chur 38"
call lineout file

large = "/tmp/large.txt"
do while lines(file) > 0
  line = linein(file)
  if word(line, 2) > 100 then call lineout large, line
end
call lineout large
do while lines(large) > 0
  say linein(large)
end
```

```settings
spec: builtins/linein.html
```
