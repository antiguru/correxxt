/* Hot loops inside blocks with FINALLY clauses, and inside the clauses,
   leave them by every route with the same results whether or not the JIT
   takes the inner loops (r[instr.finally.runs]). */
n = 0
f = 0
do
  loop i = 1 to 20000
    n = n + 1
    if i = 19999 then leave
  end
  loop i = 1 to 20000
    n = n + 1
    if i = 19998 then x = 1/0
  end
catch syntax
  say 'caught' n
finally
  loop k = 1 to 20000
    f = f + 1
  end
  say 'clause' f
end
say g()
m = 0
loop j = 1 to 3
  do
    loop i = 1 to 10000
      m = m + 1
      if i = 9000 then iterate j
    end
  finally
    m = m + 100000
  end
end
say m
exit
g:
  t = 0
  do
    loop i = 1 to 20000
      t = t + i
      if i = 15000 then return t
    end
  finally
    loop i = 1 to 20000
      t = t - 1
    end
  end
