do hex over .array~of('00','ff','fF','aB','4','4 1424','','414','41 42')
  say '['hex']' c2x(x2c(hex)) c2x(hex~x2c)
end
do hex over .array~of('4G','G4',' 4','4 ','4 4','414 243')
  say '['hex']' bif(hex) method(hex)
end
::routine bif
  use arg input
  signal on syntax name caught
  answer = x2c(input)
  return 'OK' c2x(answer)
caught:
  return condition('o')~code
::routine method
  use arg input
  signal on syntax name caught
  answer = input~x2c
  return 'OK' c2x(answer)
caught:
  return condition('o')~code
