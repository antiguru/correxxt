count = 0
signal on novalue name missing
do i = 1 to 2
  count = count + 1
  answer = absent + 1
end
exit 2
missing:
say count sigl condition('C')
