/* A program containing expressions, templates and distinct code bodies. */
parse arg a b
if a = 'x' then say b || a
do i = 1 to 3
  say f(i)
end
::routine f
use arg x
return x + 1
::class sample
::method value
return .array~of(1, 2)
