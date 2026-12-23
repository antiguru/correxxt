/* A caught condition object, and the guard of an enclosing block that is
   still open, survive collections run while the CATCH clause and the code
   after it allocate (r[instr.catch.variable], r[instr.catch.covers]). */
do
  loop i = 1 to 3
    do
      a = .array~of(i, i * 2)
      x = a[1] / 0
    catch c = syntax
      parts = .array~new
      do k = 1 to 20
        parts~append(copies(k, 3) || c~code)
      end
      say i c~code c~instruction parts~items condition('o')~code
    end
  end
  y = .nil~nosuchmethod
catch d = nomethod
  t = .table~new
  do k = 1 to 20
    t[k] = .array~of(k, d~condition)
  end
  say d~condition d~instruction t~items t[20][2] c~code
end
say condition('c') condition('i')
