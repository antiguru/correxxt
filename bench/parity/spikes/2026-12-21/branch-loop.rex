/* Exact same RHS numeric value. The variable RHS cannot lower. */
trace off
parse arg n mode
if n = '' then n = 100000
a = 1.1
two = 2
hits=0
if mode = 'variable' then do n
  if a < two then hits = hits + 1
end
else do n
  if a < 2 then hits = hits + 1
end
say hits
