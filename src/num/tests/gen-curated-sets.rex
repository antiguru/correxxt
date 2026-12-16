/* Regenerates the curated differential case sets.

   The random sets come from `cargo run -p correxxt-num --bin gen-cases -- <seed> <n>`,
   which is seeded and therefore reproducible on its own. These curated sets were
   originally built by ad-hoc scripts that lived only in a session scratchpad, so
   they are captured here — the value lists encode which shapes actually find
   bugs, and rebuilding them from nothing costs a multi-minute oracle run each.

   `fmt` and `fmt2` are RECONSTRUCTIONS, not byte-exact copies: they emit 1800
   and 6720 cases where the scratchpad originals had 1116 and 7080. The argument
   lists were re-derived rather than recovered, so the coverage overlaps heavily
   but is not identical. Both reconstructions were run against the oracle and
   sit at 0 divergences, so they are sound sets — they are simply not the same
   sets, and no claim should be made that a pass here reproduces a pass there.
   `fmt3` and `fmtedge` were written from this file and do reproduce byte for
   byte; that was checked with `diff`.

   Usage:  rexx gen-curated-sets.rex <name> > cases.txt
           names: addsub addsub2 muldiv md2 pow cmp fmt fmt2 fmt3 fmtedge
                  fmtcarry signblank

   Then, from the repo root:
       build/bin/rexx src/num/tests/data-addsub-oracle.rex cases.txt
   for arithmetic and comparison, or data-format-oracle.rex for fmt/fmt2. */
signal on syntax name failed
tab = '09'x

arithA = .array~of('0', '1', '-1', '5', '-5', '9', '10', '99', '100', '-100', '0.1', '0.5',,
  '-0.5', '1.5', '1.50', '0.05', '999999999', '1000000000', '123456789', '987654321', '1e5',,
  '1e-5', '1e9', '1e-9', '0.000001', '12.3400', '1.000000001', '9.999999995', '-0.000500',,
  '2.5', '-2.5', '1e18', '1e-18')
arithB = .array~of('7', '-7', '0.007', '70000', '7.0000007', '6.66666665', '3.5', '-3.5',,
  '0.25', '2500000', '8e7', '8e-7', '1e17', '1e-17', '999999999999', '0.999999999', '111111111',,
  '1.9999999995', '-0.0000001', '54321.12345', '1e-3', '5e-4', '0.0001', '1000001',,
  '9999999999999999', '-0')
muldivA = .array~of('0', '1', '-1', '2', '-2', '3', '7', '-7', '10', '100', '0.5', '-0.5',,
  '0.1', '0.25', '1.5', '-1.5', '1.50', '999999999', '1000000000', '123456789', '1e5', '1e-5',,
  '1e9', '1e-9', '3.14159', '2.5', '-2.5', '0.001', '7.7', '1e18', '1e-18', '6.66666665',,
  '0.0000001')
powBases = .array~of('0', '1', '-1', '2', '-2', '3', '10', '0.5', '-0.5', '1.5', '1.50', '0.1',,
  '7', '-7', '100', '1e5', '1e-5', '123456789', '3.14159', '0.001', '2.5', '9.99999999',,
  '1e100', '1e-100')
powExps = .array~of('0', '1', '-1', '2', '-2', '3', '-3', '10', '-10', '20', '100', '-100',,
  '1e2', '2.5', '0.5', '1e10', '999999999', '-999999999', '1000000000', '7', '-7', '33')
cmpVals = .array~of('1', '1.0', '1.00', '01', '0', '-0', '0.0', '2', '-2', '1e2', '100',,
  '100.0', '0.1', '.1', '1e-2', '0.01', ' 1', '1 ', 'abc', 'ABC', 'a', 'b', '', '  ', '1a',,
  '-1', '+1', '1E2', '999999999', '1000000000', '0.999999999', '1.000000001', '3.14', '3.140')
cmpOps = .array~of('=', '<', '>', '<=', '>=', '\=', '<>', '><', '==', '\==', '<<', '>>', '<<=',,
  '>>=')
fmtNums = .array~of('3.14159', '-3.14159', '0', '-0', '1', '-1', '12345.6789', '-12345.6789',,
  '0.000012345', '1e10', '1e-10', '1e100', '1e-100', '999999999', '1000000000', '1.5', '2.5',,
  '-2.5', '0.5', '-0.5', '100', '0.001', '123456789.987654321', '9.9999995', '0.99999995',,
  '1e5', '-1e5', '0.10', '1.00', '10.50')
fmt3Nums = .array~of('7.25', '-7.25', '9.5', '10.5', '99.5', '-99.5', '12', '123', '1234',,
  '1e0', '1e1', '1e2', '1e3', '5e0', '5e1', '5e2', '0.0999', '0.00999', '9.99e-1', '1.001e2',,
  '-1.001e2', '8', '-8', '80', '800', '8000', '0.25', '-0.25', '1e-1', '1e-2', '1e-3', '1e-9',,
  '0.000000001', '0.0001234', '2e-7', '999.999', '1000.0001', '77777777.7', '6.02e23',,
  '1.6e-19', '0e0')
signblankA = .array~of('+ 3', '- 3', '+  3', '-   3', '  + 3  ', '+ .5', '- .5', '+ 3.', '+ 0',,
  '- 0', '+ 1e2', '- 1e-2', '+ 12345678901', '+' || tab || '3', tab || '+ 3' || tab,,
  '3' || tab, '+ 3.14', '+ 999999999', '- 0.000001', '+ 3 e2', '3 4', '+ - 3', '++ 3', '3e 2',,
  '3e+ 2', '+ ', '+', '- .', '+ abc')

sets = 'addsub addsub2 muldiv md2 pow cmp fmt fmt2 fmt3 fmtedge fmtcarry signblank'
args = .syscargs~allItems
if args~items <> 1 then call usage
name = args[1]
if wordpos(name, sets) = 0 | words(name) <> 1 then call usage
select
  when name == 'addsub' then out = binary(arithA, .array~of('+', '-'), .array~of(1, 3, 9, 15))
  when name == 'addsub2' then
    out = binary(arithB, .array~of('+', '-'), .array~of(2, 4, 6, 7, 11, 20))
  when name == 'muldiv' then
    out = binary(muldivA, .array~of('*', '/', '%', '//'), .array~of(1, 3, 9, 15))
  when name == 'md2' then
    out = binary(arithB~copy~~appendAll(.array~of('13', '17', '0')),,
      .array~of('*', '/', '%', '//'), .array~of(2, 4, 6, 7, 11, 20))
  when name == 'pow' then do
    out = .array~new
    do d over .array~of(1, 3, 9, 15)
      do a over powBases
        do exponent over powExps
          out~append(d'|'a'|**|'exponent)
        end
      end
    end
  end
  when name == 'cmp' then out = binary(cmpVals, cmpOps, .array~of(1, 9))
  when name == 'fmt' then
    out = fmt(fmtNums, .array~of(5, 9), .array~of('', '1', '4', '10'),,
      .array~of('', '0', '2', '4'), .array~of('0', '2', '4'), .array~of('', '0', '2'),,
      .array~of('', '0', '1', '2', '3'))
  when name == 'fmt2' then
    out = fmt(fmtNums, .array~of(1, 3, 9, 15), .array~of('', '0', '1', '2', '6', '12'),,
      .array~of('', '0', '1', '3', '8'), .array~of('', '0', '1', '2', '5'),,
      .array~of('', '0', '1', '4'), .array~of('', '0', '1', '2', '5', '9'))
  when name == 'fmt3' then out = fmt3(fmt3Nums)
  when name == 'fmtedge' then out = fmtedge()
  when name == 'fmtcarry' then out = fmtcarry()
  when name == 'signblank' then out = signblank(signblankA)
end
do line over out
  say line
end
exit 0

usage:
  .stderr~say('usage: rexx gen-curated-sets.rex <'translate(sets, '|', ' ')'>')
  exit 1

failed:
  problem = condition('O')
  .stderr~say('gen-curated-sets:' problem~message '(line' problem~position')')
  exit 1

::routine binary
  use strict arg vals, ops, digits
  out = .array~new
  do d over digits
    do a over vals
      do rhs over vals
        do op over ops
          out~append(d'|'a'|'op'|'rhs)
        end
      end
    end
  end
  return out

::routine fmt
  use strict arg nums, digits, befores, afters, expps, expts, places
  out = .array~new
  do d over digits
    do n over nums
      do a over places
        out~append(d'|TRUNC|'n'|'a'|||')
      end
      do before over befores
        do a over afters
          out~append(d'|FORMAT|'n'|'before'|'a'||')
        end
      end
      do p over expps
        do t over expts
          out~append(d'|FORMAT|'n'|||'p'|'t)
        end
      end
    end
  end
  return out

/* Independent third set: shares no values with `fmt`/`fmt2`, and reaches
   two things neither of them does.

   A digits field ending in `E` runs the case under NUMERIC FORM ENGINEERING;
   the earlier sets were SCIENTIFIC only, so the engineering path went
   untested even though it is what collapses a nonzero adjusted exponent to a
   displayed 0. The last family passes before/after *together with*
   expp/expt -- `fmt()` emits those two argument families separately, so the
   interaction where expp blank-pads an otherwise plain result was never
   exercised. Values cluster near adjusted exponent 0, 1 and 2 for the same
   reason. 15 of these differ between the two forms without erroring. */
::routine fmt3
  use strict arg nums
  out = .array~new
  do d over .array~of('5', '9', '5E', '9E')
    do n over nums
      do p over .array~of('', '0', '1', '2', '5')
        out~append(d'|TRUNC|'n'|'p'|||')
      end
      do before over .array~of('', '0', '1', '3', '6')
        do a over .array~of('', '0', '1', '3')
          out~append(d'|FORMAT|'n'|'before'|'a'||')
        end
      end
      do p over .array~of('', '0', '1', '2', '5')
        do t over .array~of('', '0', '1', '2', '4')
          out~append(d'|FORMAT|'n'|||'p'|'t)
        end
      end
      do before over .array~of('', '2')
        do a over .array~of('', '3')
          do p over .array~of('', '0', '2')
            do t over .array~of('', '0')
              out~append(d'|FORMAT|'n'|'before'|'a'|'p'|'t)
            end
          end
        end
      end
    end
  end
  return out

/* Exponent extremes, plus values that are not numbers at all.

   Two shapes here will fill a disk if you widen them carelessly, because
   both are faithful to the interpreter rather than wrong. `expp` of 0
   suppresses exponential form, so `format(1e999999999,,,0)` really is a
   billion plain digits; and TRUNC never uses exponential form at all, so
   TRUNC of any huge value is equally large. Every FORMAT argument set below
   therefore keeps exponential form, and TRUNC is confined to values whose
   plain form is short.

   The unparseable values are the point of the set: they are what showed the
   harness had been asserting the wrong error number for them. */
::routine fmtedge
  fmtArgs = .array~of('|||', '0|||', '|9||', '||9|0', '9|9|9|9', '|||0', '|||1',,
    '||12|', '3|3|12|4', '||1|')
  big = .array~of('1e999999999', '-1e999999999', '1e-999999999', '9.99999999e999999998',,
    '1e999999998', '-9.9e-999999999', '1e300', '1e-300')
  small = .array~of('1e300', '1e-300', '3.9', '0.000012345', '-7.25', '1e20', '1e-20', '0')
  out = .array~new
  do n over big
    do d over .array~of('1', '9', '15', '20', '9E', '15E')
      do a over fmtArgs
        out~append(d'|FORMAT|'n'|'a)
      end
    end
  end
  do n over small
    do d over .array~of('1', '9', '15', '20')
      do p over .array~of('', '0', '1', '5', '20')
        out~append(d'|TRUNC|'n'|'p'|||')
      end
    end
  end
  return out

/* The exponent-width check on the far side of a rounding carry.

   `format(9.996E99,,0,2)` raises 93 in the interpreter: rounding to zero
   decimals carries, the exponent goes from 99 to 100, and three digits no
   longer fit the two-wide `expp` field. A version that checks the width
   only *before* the carry answers `1E+100` instead, and 21,296 existing
   FORMAT cases all missed it, because the successful-render path agrees at
   the same boundary — only the error path diverges.

   So this set is deliberately narrow: mantissas that carry into an extra
   integer digit, at exponents just below a power-of-ten boundary where the
   carry widens the exponent too, crossed with `expp` values on either side
   of the width that results. */
::routine fmtcarry
  carriers = .array~of('9.996', '9.9996', '9.99996', '9.5', '9.95', '9.999999999',,
    '8.996', '9999999999.6', '99999999.96', '9.996', '1.996')
  exps = .array~of('', 'E9', 'E99', 'E999', 'E-9', 'E-99', 'E-999', 'E10', 'E100')
  out = .array~new
  do d over .array~of('9', '15', '9E', '15E')
    do c over carriers
      do e over exps
        n = c || e
        do after over .array~of('', '0', '1', '2')
          do expp over .array~of('', '1', '2', '3', '4')
            out~append(d'|FORMAT|'n'||'after'|'expp'|')
            out~append(d'|FORMAT|'n'||'after'|'expp'|10')
          end
        end
      end
    end
  end
  return out

/* Blanks between a sign and its digits, and blank/tab edge handling.

   The oracle's number scan skips blanks and
   tabs after a sign, so `'+ 3'` is the number 3 -- legal there, at either
   end, and nowhere else. None of the other eleven sets can see this: no
   generator above emits a blank after a sign, which is how a parser that
   rejected `'+ 3'` outright sat at 0 divergences across all 126,048 of
   their cases. The invalid spellings (`'+ 3 e2'`, `'3 4'`, `'++ 3'`, a
   bare or blank-followed sign) matter as much as the valid ones -- both
   directions were wrong before the fix. `**` is deliberately absent from
   the operator list: a non-numeric power operand raises through a
   different path than the <E41> this harness models for the other
   operators. */
::routine signblank
  use strict arg vals
  ops = .array~of('+', '-', '*', '/', '%', '//', '=', '==', '<', '<<')
  out = .array~new
  do d over .array~of(3, 9)
    do a over vals
      do op over ops
        do rhs over .array~of('0', '2', '+ 2', '- 1.5')
          out~append(d'|'a'|'op'|'rhs)
        end
      end
    end
  end
  return out
