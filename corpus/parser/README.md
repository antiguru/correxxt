# Programs for the parser

What reading a program must answer: whether it is accepted, and if not, the error, its line and the
clause that the error report shows. For an accepted program, also what it prints and what
`TRACE INTERMEDIATES` writes.

| File | What it holds |
|---|---|
| `*.cases` | 241 programs by subject, each with its output, errors and trace. `cases.py` runs them and describes the format. |
| `checksums.txt` | A checksum of the answers to every 400 of two million small programs, which `check.py` makes again in each run. |
| `collected.txt` | One of the families of small programs, a program on each line, with %XX for a byte. |
| `driver.rex` | Runs many small programs in one process, for `check.py`. |

The scripts are in `scripts/parser_tests/`. `families.py` makes most of the small programs by rule:
every arrangement of a few pieces, such as three operator characters in a row. `random_programs.py`
makes the others from a seed: programs that run, expressions whose evaluation is noted step by step,
nested blocks, and damaged copies of all three.

```sh
scripts/parser_tests/cases.py target/release/rexx
scripts/parser_tests/check.py check target/release/rexx --sample 40    # a few seconds
scripts/parser_tests/check.py check target/release/rexx                # all of them, a few minutes
```

When a checksum differs, `check.py` builds the interpreter of the commit that last wrote the
checksums, runs the programs of that group with both, and prints those that changed. After a wanted
change, `check.py record target/release/rexx` writes the checksums anew, and the commit says which
programs changed and why.

Accepted or refused, the error number, its line and the output are strict. When one program has
several faults, the specification leaves open which one is reported (`r[conv.error.precedence]`),
so a change there needs only a look. The wording of messages is open too, and no answer holds it.
