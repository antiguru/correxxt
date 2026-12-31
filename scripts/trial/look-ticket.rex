pipe = .stream~new('\\.\pipe\demo')
pipe~open('read nobuffer')
say pipe~chars
say pipe~charin(, 3)~c2x
say pipe~charin(, 3)~c2x
