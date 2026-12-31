'mkfifo demo; (printf abcdef; sleep 1) > demo &'
pipe = .stream~new('demo')
pipe~open('read nobuffer')
say pipe~chars
say pipe~charin(, 3)~c2x
say pipe~charin(, 3)~c2x
