/* An image whose header records 6.07 runs its 6.07 forms. */
do
  throw user oops description 'thrown'
catch c = user oops
  say 'caught' c~condition c~description
finally
  say 'finally'
end
say filespec('name', '/a/b/c.rex')
say errortext(40.1, 'F')
call r
exit
r: procedure
  loop 1
    throw syntax 40.1 additional ('G')
  catch syntax
    say 'caught syntax'
  end
  return
