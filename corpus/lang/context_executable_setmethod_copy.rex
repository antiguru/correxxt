/* setMethod installs a copy: the method object gets its scope first, and
 * what is installed is a copy of the now-scoped object. */
m = .method~new('x', 'return .context~executable')
o = .t~new
say o~go(m) == m
::class t
::method go
  use arg m
  self~setMethod('x', m)
  return self~x
