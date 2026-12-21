/* Generate original shipment rows for the data-intensive parity fixture.
   The final argument is the output path, including any internal spaces. */
numeric digits 18
parse arg rows output
if datatype(rows, 'W') = 0 then exit 2
if rows < 1000 | rows > 1000000 | output = '' then exit 2
f = .stream~new(output)
if f~open('write replace') \== 'READY:' then exit 3
do i = 0 to rows - 1
  day = (i * 17) // 365 + 1
  flag = substr('ANR', i // 3 + 1, 1)
  state = substr('FO', (i % 3) // 2 + 1, 1)
  units = 1 + (i * 41) // 50
  cents = 100 + (i * 7919) // 99001
  disc = (i * 37) // 1001
  tax = (i * 67) // 801
  if f~lineout(day || '|' || flag || '|' || state || '|' || units || '|' || ,
      cents || '|' || disc || '|' || tax) \= 0 then exit 3
end
f~close
