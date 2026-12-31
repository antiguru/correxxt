/* A lexer, a recursive descent parser and an evaluator of small expressions,
   whose short methods send one another in turn, so that few sends enter the
   method the send before them entered. 4,000 expressions. */
total = 0
n = 4000
do k = 1 to n
  p = .parser~new('(1+2)*3-4*(5+6*(7-2))+'k'*(3+4)-(8-3)*2')
  tree = p~expr
  total += tree~eval + tree~size
end
say total
::class lexer
::method init
  expose text pos
  use arg text
  pos = 1
::method peek
  expose text pos
  if pos > text~length then return ''
  return text~subchar(pos)
::method advance
  expose pos
  pos += 1
::method number
  expose text pos
  start = pos
  do while self~isdigit(self~peek)
    self~advance
  end
  return text~substr(start, pos - start)
::method isdigit
  use arg c
  return c \== '' & c~datatype('W')
::class parser
::method init
  expose lex
  use arg text
  lex = .lexer~new(text)
::method expr
  expose lex
  left = self~term
  do while self~at('+') | self~at('-')
    op = lex~peek
    lex~advance
    left = .binary~new(op, left, self~term)
  end
  return left
::method term
  expose lex
  left = self~factor
  do while self~at('*')
    op = lex~peek
    lex~advance
    left = .binary~new(op, left, self~factor)
  end
  return left
::method factor
  expose lex
  if self~at('(') then do
    lex~advance
    e = self~expr
    lex~advance
    return e
  end
  return .number~new(lex~number)
::method at
  expose lex
  use arg c
  return lex~peek == c
::class node
::method size
  return 1
::class number subclass node
::attribute value
::method init
  use arg v
  self~value = v
::method eval
  return self~value
::class binary subclass node
::method init
  expose op l r
  use arg op, l, r
::method size
  expose l r
  return 1 + l~size + r~size
::method eval
  expose op l r
  a = l~eval; b = r~eval
  select case op
    when '+' then return a + b
    when '-' then return a - b
    otherwise return a * b
  end
