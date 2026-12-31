parse arg name how ',' look ',' reads
pipe = .stream~new(name)
say '==' name how',' look',' reads
pipe~open(how)
select case strip(look)
  when 'chars' then say 'chars' pipe~chars
  when 'lines' then say 'lines' pipe~lines
  otherwise nop
end
do word over reads~makeArray(' ')
  if word == '' then iterate
  if word == 'l' then answer = pipe~linein; else answer = pipe~charin(, word)
  say '  read' word':' length(answer) answer~c2x pipe~state
end
