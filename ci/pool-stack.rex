/* Native code that a handler of Error 11.1 calls has stack left on a thread of the pool, however
 * the recursion got there. The library's tests check the same on Linux and macOS; they do not
 * build on Windows. */
call poolStackNote
other = .deepest~new~start('release')
if poolStackSend(.deepest~new) \== 'done' then exit 2
exit other~result

::requires 'pool-stack' library

::class deepest
::method run
  expose how code filled
  do how over .array~of('sort', 'string', 'operator', 'array', 'hash')
    code = ''
    self~deeper
    if code <> 11.1 | filled <> 1 then do
      say how': error' code', on a pool thread:' filled
      return how
    end
  end
  return 'done'
::method release
  return poolStackRelease()
::method deeper
  expose how code filled
  signal on syntax
  select case how
    when 'sort' then x = .array~of(2, 1)~sortWith(self)
    when 'string' then x = '' || self
    when 'operator' then x = self + 1
    when 'array' then do x over self; nop; end
    when 'hash' then x = .set~of(self)
  end
  return 1
syntax:
  if code = '' then do
    code = condition('o')~code
    filled = poolStackFill()
  end
  return 1
::method compare
  self~deeper
  return 0
::method makeString
  self~deeper
  return ''
::method makeArray
  self~deeper
  return .array~new
::method hashCode
  self~deeper
  return 1
::method '+'
  self~deeper
  return 0
