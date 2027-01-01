/* Loads a package from native code while another activity runs its prologue: from a library
   routine's call and from an attached thread, by LoadPackage and by LoadPackageFromData. The
   prologue ends only once the load has had time to answer, so `loaded` comes before its end where
   the load does not wait.
   spec: env.search.required */
do who over 'call', 'thread'
  do how over 'file', 'data'
    call load who, how
  end
end
::requires 'attach' LIBRARY
::routine load
  use arg who, how
  name = who'-'how'.cls'
  source = 'say "'name' starts"; .environment~inside = 1;',
    'do until .environment~go = 1; call SysSleep 0.01; end; say "'name' ends"'
  .environment~inside = 0
  .environment~go = 0
  loader = .loader~new
  if how = 'file' then do
    call SysFileDelete name
    call lineout name, source
    call lineout name
    arguments = .array~of(name)
  end
  else arguments = .array~of(name, source)
  first = loader~start('viacall', arguments)
  do until .inside
    call SysSleep 0.01
  end
  .opener~new~start('go')
  if who = 'call' then package = loader~viacall(arguments)
  else package = loader~viathread(arguments)
  say 'loaded'
  say 'the same package:' (package == first~result)
::class opener
::method go
  call SysSleep 0.5
  .environment~go = 1
::class loader
::method viacall unguarded
  use arg arguments
  if arguments~items = 1 then return AtLoad(arguments[1])
  return AtLoad(arguments[1], arguments[2])
::method viathread unguarded
  expose package
  use arg arguments
  drop package
  if arguments~items = 1 then call AtLoadSend self, 1, arguments[1]
  else call AtLoadSend self, 1, arguments[1], arguments[2]
  do until var('package')
    call SysSleep 0.01
  end
  return package
::method loaded unguarded
  expose package
  use arg package
