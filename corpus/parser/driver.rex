/* driver.rex MODE PROGRAMS ANSWERS

   Reads many small programs from the file PROGRAMS and writes a line for each to ANSWERS. A program
   stands as its length, a line end, its text and a line end. MODE says what is done with it:

     translate   It is read as a program and does not run.
     interpret   It is read as the text of an INTERPRET and does not run.
     call        It runs. The answer has the value that it returns.
     run         It runs under TRACE INTERMEDIATES. The answer has its output and the trace.
     order       It is an expression, and RETURN evaluates it with variables that hold objects. The
                 answer has the messages and calls in their order.

   An answer starts with "ok" when the program could be read, or else has the error, its line, and
   the clause that the error report shows, or "-" when it shows none. For an INTERPRET it has the
   error alone. An error while the program runs is "run" and its code. Bytes outside of '20'x to
   '7E'x are written as %XX. */
parse arg mode programs answers .
in = .stream~new(programs)
text = in~charIn(1, in~chars)
in~close
.local~e1 = .noted~new('.E1')
.local~e2 = .noted~new('.E2')
results = .array~new
position = 1
do while position <= text~length
  lineEnd = text~pos('0A'x, position)
  size = text~substr(position, lineEnd - position)
  program = text~substr(lineEnd + 1, size)
  if mode == 'interpret' then results~append(readInterpret(program))
  else results~append(answer(mode, program))
  position = lineEnd + size + 2
end
out = .stream~new(answers)
out~open('write replace')
do line over results
  out~lineOut(line)
end
out~close

::routine answer
  use arg mode, program
  signal on syntax name refused
  lines = splitLines(program)
  select case mode
    when 'order' then do
      if lines~isEmpty then lines~append('')
      lines[1] = 'return' lines[1]
      lines~insert(.resources~variables[1], .nil)
    end
    when 'run' then lines~append('::options trace i')
    otherwise nop
  end
  routine = .routine~new('t', lines, .context~package)
  if mode == 'translate' then return 'ok'
  collected = .collector~new
  if mode == 'run' then do
    previousOutput = .output~destination(collected)
    previousTrace = .traceOutput~destination(collected)
  end
  .local~log = .array~new
  drop result
  signal on syntax name failed
  routine~call(.noted~new('A'), .noted~new('B'), .noted~new('C'), .noted~new('D'))
  if var('RESULT') then answer = 'ok' shown(result); else answer = 'ok -'
  signal done

failed:
  answer = 'run' condition('o')~code

done:
  if mode == 'run' then do
    .output~destination(previousOutput)
    .traceOutput~destination(previousTrace)
    do while queued() > 0
      parse pull
    end
    return answer printable(collected~text)
  end
  if mode == 'order' then return answer .log~makeString('L', ';')
  return answer

refused:
  error = condition('o')
  report = error~traceback~firstItem
  mark = report~pos('*-*')
  clause = report~substr(mark + 4)~strip('T')
  /* A line without a number names a built-in method, or says that the source is missing. */
  if clause == '' | report~left(mark - 1) = '' then clause = '-'
  if report~pos('no source available') > 0 then clause = '-'
  return error~code error~position printable(clause)

::routine readInterpret
  use arg program
  signal on syntax name refused
  /* An error in the text is raised before the SIGNAL runs. */
  interpret 'signal accepted;' program
accepted:
  return 'ok'
refused:
  return condition('o')~code

/* The lines of a program. No byte but a line feed ends one. */
::routine splitLines
  use arg text
  lines = .array~new
  start = 1
  do while start <= text~length
    lineEnd = text~pos('0A'x, start)
    if lineEnd = 0 then lineEnd = text~length + 1
    lines~append(text~substr(start, lineEnd - start))
    start = lineEnd + 1
  end
  return lines

::routine shown
  use arg value
  select
    when value~isA(.noted) then return value~name
    when value~isA(.string) then return printable(value)
    when value~isA(.array) then do
      items = ''
      do i = 1 to value~size
        if i > 1 then items ||= ','
        if value~hasIndex(i) then items ||= shown(value[i])
      end
      return '['items']'
    end
    otherwise return '{'value~class~id'}'
  end

::routine printable
  use arg text
  if text~verify(xrange('20'x, '24'x) || xrange('26'x, '7E'x)) = 0 then return text
  written = .mutableBuffer~new
  do i = 1 to text~length
    byte = text~subChar(i)
    if byte << ' ' | byte >> '~' | byte == '%' then written~append('%', byte~c2x)
    else written~append(byte)
  end
  return written~string

/* What the programs of the mode "order" start with. */
::resource variables
address nowhere; use arg a, b, c, d; v1 = d; _x = c; !q = b; then = a; to = b; with = c; s. = d; s.1 = a; s.a = b; s.a.b = c; s..a = d; drop result
::END

/* Takes the lines of the output and of the trace. */
::class collector subclass outputStream
::method init
  expose lines
  lines = .mutableBuffer~new
::method lineOut
  expose lines
  use arg line = ''
  /* A line of the trace comes as an object. */
  line = line~makeString
  /* What the trace writes at the start and the end of a routine is a message, and may change. */
  if wordPos(line~word(1), '>I> <I<') > 0 then line = line~word(1)
  lines~append(line, '0A'x)
  return 0
::method say
  forward message('lineOut')
::method charOut
  expose lines
  use arg text = ''
  lines~append(text)
  return 0
::method text
  expose lines
  return lines~string

/* Notes a message or a call with its receiver and arguments, and answers an object for its result,
   whose name is the number of the note. */
::routine note
  use arg what, arguments
  do i = 1 to arguments~size
    if arguments~hasIndex(i) then what = what shown(arguments[i]); else what = what '_'
  end
  .log~append(what)
  return .noted~new(.log~items)

::routine f public
  return note('F(', arg(1, 'A'))
::routine g public
  return note('G(', arg(1, 'A'))

::class noted
::attribute name get
::method init
  expose name
  use arg name
::method string
  expose name
  return name
::method m
  return note(self~name'~m', arg(1, 'A'))
::method n
  return note(self~name'~n', arg(1, 'A'))
::method '[]'
  return note(self~name'[]', arg(1, 'A'))
::method ' '
  return note(self~name 'blank', arg(1, 'A'))
::method ''
  return note(self~name 'abuttal', arg(1, 'A'))
::method '+'
  return note(self~name '+', arg(1, 'A'))
::method '-'
  return note(self~name '-', arg(1, 'A'))
::method '\'
  return note(self~name '\', arg(1, 'A'))
::method '*'
  return note(self~name '*', arg(1, 'A'))
::method '/'
  return note(self~name '/', arg(1, 'A'))
::method '%'
  return note(self~name '%', arg(1, 'A'))
::method '//'
  return note(self~name '//', arg(1, 'A'))
::method '**'
  return note(self~name '**', arg(1, 'A'))
::method '||'
  return note(self~name '||', arg(1, 'A'))
::method '='
  return note(self~name '=', arg(1, 'A'))
::method '\='
  return note(self~name '\=', arg(1, 'A'))
::method '<>'
  return note(self~name '<>', arg(1, 'A'))
::method '><'
  return note(self~name '><', arg(1, 'A'))
::method '=='
  return note(self~name '==', arg(1, 'A'))
::method '\=='
  return note(self~name '\==', arg(1, 'A'))
::method '>'
  return note(self~name '>', arg(1, 'A'))
::method '<'
  return note(self~name '<', arg(1, 'A'))
::method '>='
  return note(self~name '>=', arg(1, 'A'))
::method '<='
  return note(self~name '<=', arg(1, 'A'))
::method '\>'
  return note(self~name '\>', arg(1, 'A'))
::method '\<'
  return note(self~name '\<', arg(1, 'A'))
::method '>>'
  return note(self~name '>>', arg(1, 'A'))
::method '<<'
  return note(self~name '<<', arg(1, 'A'))
::method '>>='
  return note(self~name '>>=', arg(1, 'A'))
::method '<<='
  return note(self~name '<<=', arg(1, 'A'))
::method '\>>'
  return note(self~name '\>>', arg(1, 'A'))
::method '\<<'
  return note(self~name '\<<', arg(1, 'A'))
::method '&'
  return note(self~name '&', arg(1, 'A'))
::method '|'
  return note(self~name '|', arg(1, 'A'))
::method '&&'
  return note(self~name '&&', arg(1, 'A'))
