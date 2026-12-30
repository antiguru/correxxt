pipe = .stream~new(arg(1))
pipe~open('read')
call SysSleep 1
do 2
  line = pipe~linein
  say length(line) '['right(line, 3)']' pipe~state pipe~description
end
