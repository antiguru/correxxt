# Where the arithmetic and the calendar come from

The decimal arithmetic (`src/num/src/`) and the builtins DATE and TIME
(`src/correxxt/src/builtin/datetime.rs`) were written anew in December 2026.
The author worked from a branch that held the interfaces, the tests and the
specification, with every function below left to be written, and from the notes
that came with that branch. The author read neither the code that stood there
before nor ooRexx's source, and no page that quotes either.

A result that the specification leaves open, such as the last digit of a long
power, was matched to recorded results of the earlier program, not to a method.

| Function | Derived from |
| --- | --- |
| `Number::add_signed` | `num.arithmetic.addsub`: the two places it names, computed on whole numbers of the lower one |
| `packed` | Our own derivation: digits a byte each, added in one machine word with a bias of 246 a byte, which is the known way to add packed decimals (bias 6 a half byte) carried over to bytes. The joining of digits to a number by pairs is a common technique; the constants of the divisions by 10 and 100 were chosen and are tested over their whole range |
| `Number::mul`, `limbs::schoolbook` | `num.arithmetic.cut`, `.digits`; multiplication by columns, with Karatsuba's method above 48 limbs as the branch had it |
| `Number::div`, `limbs::divide_in_place`, `quotient_digits` | `num.arithmetic.divide`, `.integer`, `num.limits.underflow`; long division by Knuth, *The Art of Computer Programming*, volume 2, 4.3.1, algorithm D. A long quotient is worked out in runs that double, our own choice |
| `Number::pow` | `num.arithmetic.power` and `num.limits.power`; the working precision and the left-to-right binary method are those of M. F. Cowlishaw, *The Rexx Language*, on `**` |
| `numeric_order` | `num.comparison.numeric`: the difference judged digit by digit from the front, stopped once the digits that follow cannot change its sign or bring it below five units; our own derivation |
| `string_order` | `expr.comparison.blanks` and the notes, which add how a blank inside the longer operand compares |
| `round_change`, `round_digits` | `bif.index.num.round` |
| `whole_value`, `int64_value`, `unsigned_int64_value`, `unsigned_whole_number` | `conv.whole.digits`, `num.settings.digits`, `num.settings.fuzz`; the limits of 64 bits as the notes give them |
| `is_integer`, `to_integer` | The notes, and `tests/rounding.rs` |
| `format_with`, `render_unrounded` | The page on FORMAT, `bif.index.num.write` and `.sci`; the layout helpers were on the branch |
| `Scaled::add_rounded` | `num.arithmetic.addsub`, as `add_signed`, on machine integers |
| `date`, `time` and what they call | The pages on DATE and TIME and `bif.index.dt.*`. Days and dates are converted by Howard Hinnant's published `days_from_civil` and `civil_from_days`, which `civil.rs` already held |
| `elapsed_reading` | `bif.time.elapsed.*` |
| `ClauseClock` (`src/correxxt/src/clause_clock.rs`) | `bif.time.elapsed.*` and `bif.index.dt.stamp`, with `.scope`: the two things the rules tell apart, what one clause goes by and what the clauses after it count from. The packing in two words is our own |

The branch still held the fields and comments that kept the elapsed clock's state
in an activation, and the author's first `elapsed_reading` used them.
`ClauseClock` replaces them all and was designed from the rules named above.

The specification pages were wrong or silent at a few edges, which running programs
on ooRexx showed. The author was given a list of rules of behaviour with tables of
programs and their outputs (`edge-rules.md`, made in December 2026 and kept outside
this repository), which says nothing about how ooRexx works inside. From that list
come:

* the time of day that `read_date` keeps for F and T;
* `check_top`, the overflow of a comparison at the upper end of the range, worked
  out with the functions for rounding and `-`;
* the range check of every number given to MAX and MIN (`max_min_over`);
* the check of an even quotient at its last digit that is not zero (`Quotient::new`).
