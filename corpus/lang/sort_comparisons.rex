/* What a comparator's answer does to a sort. Which items are compared, how
 * often and in which order is not specified (r[class.array.sort]), so the
 * comparators print nothing.
 *
 * The answer is read as a number, so '1.0' and '-1.0' order the array while
 * 'abc' is 26.903. The default order, which sends `compareTo`, raises 26.902
 * instead.
 *
 * The refusals are raised inline and not in an internal routine, because a
 * trap runs in the variable pool of the routine that raised the condition.
 *
 * The last send is untrapped, so that its report is compared too. rc 230.
 */

small = .Array~of(3,1,2)
small~sortWith(.Difference~new)
say 'three' small~makeString('L',',')

nine = .Array~of(5,3,8,1,9,2,7,4,6)
nine~sortWith(.Difference~new)
say 'nine' nine~makeString('L',',')

wide = .Array~of(11,4,15,2,9,13,6,1,14,7,3,12,5,10,8)
wide~sortWith(.Difference~new)
say 'fifteen' wide~makeString('L',',')

floats = .Array~of('b','a','c')
floats~sortWith(.Floaty~new)
say 'float results' floats~makeString('L',',')

ranked = .Array~of(.Ranked~new(2), .Ranked~new(1), .Ranked~new(3))
ranked~sort
say 'compareTo' ranked~at(1)~rank ranked~at(2)~rank ranked~at(3)~rank

signal on syntax name trapped
n = 0
pair = .Array~of('b','a')

next:
n = n + 1
select
  when n = 1 then do
    pair~sortWith(.Fixed~new('abc'))
    say n 'answered' pair~makeString('L',',')
  end
  when n = 2 then do
    pair~sortWith(.Fixed~new(''))
    say n 'answered' pair~makeString('L',',')
  end
  when n = 3 then do
    pair~sortWith(.Fixed~new('1.5'))
    say n 'answered' pair~makeString('L',',')
  end
  when n = 4 then do
    .Array~of(.Broken~new, .Broken~new)~sort
    say n 'answered sorted'
  end
  when n = 5 then do
    pair~sortWith(.Fixed~new('-1'))
    say n 'answered' pair~makeString('L',',')
  end
  when n = 6 then do
    pair~sortWith(.Fixed~new('0'))
    say n 'answered' pair~makeString('L',',')
  end
  otherwise signal done
end
signal next

trapped:
say n 'raised' rc'.'condition('E')
signal on syntax name trapped
signal next

done:
signal off syntax
pair~sortWith(.Fixed~new('abc'))

::CLASS Ranked
::METHOD init
  expose r
  use arg r
::METHOD rank
  expose r
  return r
::METHOD compareTo
  expose r
  use arg other
  return r - other~rank

::CLASS Broken
::METHOD compareTo
  return 'zzz'

::CLASS Difference SUBCLASS Comparator
::METHOD compare
  use arg l, r
  return l - r

::CLASS Floaty SUBCLASS Comparator
::METHOD compare
  use arg l, r
  if l << r then return '-1.0'
  if l >> r then return '1.0'
  return '0.0'

::CLASS Fixed SUBCLASS Comparator
::METHOD init
  expose v
  use arg v
::METHOD compare
  expose v
  return v
