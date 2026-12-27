# Say something

`SAY` writes one line. Text stands in quotes, and it does not matter whether they are double or
single. A program is a list of *clauses*, and the end of a line ends a clause. The names of
instructions can be written in capitals or small letters.

Two kinds of comment explain a program to its reader. Everything from `--` to the end of the line
is one, and everything between `/*` and `*/` is the other. The interpreter skips both.

Press *Run*, or Ctrl+Enter in the editor, and read the output below the program.

```program
/* Three clauses, one to a line */
say "Rexx runs in this page."
say 'Quotes can be single, too.'   -- and a comment can follow
SAY "Capitals change nothing."
```

```output
Rexx runs in this page.
Quotes can be single, too.
Capitals change nothing.
```

## Task

Add a fourth line at the end, which says `Now it is my turn.`

## Hint

Copy the second line, and change what stands between the quotes.

```answer
say "Rexx runs in this page."
say 'Quotes can be single, too.'
SAY "Capitals change nothing."
say "Now it is my turn."
```

```settings
spec: instructions/say.html
```
