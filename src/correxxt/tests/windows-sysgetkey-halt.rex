/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* No key is lost to a halt that ends the wait for one. The fixture types the alphabet four times
   while each call here is halted a moment after it starts. */
/* spec: util.windows.interaction.halt */
typed = xrange('A', 'Z')~copies(4)
read = ''
halted = 0
do while read~length < typed~length
  reading = .reader~new~start('key')
  call SysSleep random(0, 15) / 1000
  halted += reading~halt
  read ||= reading~result
end
if read \== typed then exit 1
/* Some calls were halted and some got their key, or the program tested nothing. */
if halted = 0 then exit 2
exit 0

::class reader
::method key
  key = ''
  signal on halt
  key = SysGetKey('NOECHO')
halt:
  return key
