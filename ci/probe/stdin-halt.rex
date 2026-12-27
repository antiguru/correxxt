.local~reading = 0
m = .r~new~start('run')
do while .local~reading = 0; call syssleep 0.01; end
call syssleep 0.2
m~halt
say 'sent'
call syssleep 2
say 'still' m~completed
exit
::class r
::method run
  signal on halt
  .local~reading = 1
  l = linein()
  say 'read ['l']'
  return
halt: say 'halted' '['l']'
