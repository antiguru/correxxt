/* Command classes. Spec rules: class.commandhandler.*,
   class.commandcontext.*, class.commandinput.*, class.commandoutput.*,
   class.nativecommandhandler.*. */

-- r[class.commandhandler.creation]
::class "CommandHandler" public mixinclass Object

-- r[class.commandhandler.command]
::method command abstract

-- r[class.commandhandler.environments]
::method environments class external 'LIBRARY REXX cmdhandler_environments'

-- r[class.commandhandler.handler]
::method handler class external 'LIBRARY REXX cmdhandler_handler'

-- r[class.commandhandler.handlers]
::method handlers class external 'LIBRARY REXX cmdhandler_handlers'

::method '!register' class private external 'LIBRARY REXX cmdhandler_register'

::method '!deregister' class private external 'LIBRARY REXX cmdhandler_deregister'

-- r[class.commandhandler.register], r[class.commandhandler.name],
-- r[class.commandhandler.register.sends]: the name is read first, then the
-- handler is asked isA, once; `.nil` is told apart without a send to it.
-- An instance of a String subclass, given or answered by `request`, is read
-- by its own characters (r[class.commandhandler.deviation.109]).
::method register class
  use strict arg environment, candidate
  if \environment~isInstanceOf:.Object(.string) then environment = environment~request('String')
  -- From here on the name is a plain string, so comparing it runs no code of
  -- the program.
  if environment~isInstanceOf:.Object(.string) then environment = environment~makeString:.string
  else environment = ''
  if environment == '' then raise syntax 93.911 array(1)
  if .nil == candidate then raise syntax 93.903 array(2)
  -- `isA` is asked once, and its answer is read as a truth value
  -- (r[class.commandhandler.deviation.239]).
  if \ ('' || candidate~isA(.CommandHandler)) then
    raise syntax 93.948 array(2, 'CommandHandler')
  return self~!register(environment, candidate)

-- r[class.commandhandler.deregister],
-- r[class.commandhandler.deregister.sends]: the handler in use is told apart
-- from `.nil` without a send to it, so `.nil` leads the comparison.
::method deregister class
  use strict arg name
  if name~isInstanceOf:.Object(.string) then name = name~makeString:.string
  else name = name~request('String')
  if \name~isInstanceOf:.Object(.string) then raise syntax 93.911 array(1)
  if '' == name then raise syntax 93.911 array(1)
  if .nil == self~handler(name) then raise syntax 98.956 array(name)
  return self~!deregister(name)


/* The context of one command. `cself` is the identity the interpreter keeps
   for the running command; `pending` is the one condition the handler asked
   for. */
-- r[class.commandcontext.creation], r[class.commandcontext.init]
::class "CommandContext" public

::method init
  expose cself environment pending inStream outStream errStream
  use strict arg cself, environment
  if \var('pending') then pending = .nil
  if \var('inStream') then inStream = .nil
  if \var('outStream') then outStream = .nil
  if \var('errStream') then errStream = .nil

-- r[class.commandcontext.environment]
::attribute environment get

-- The condition the handler asked for, as the interpreter reads it back.
::attribute pending get

::method '!check' private external 'LIBRARY REXX cmdcontext_check'
::method '!getvar' private external 'LIBRARY REXX cmdcontext_getVar'
::method '!hasvar' private external 'LIBRARY REXX cmdcontext_hasVar'
::method '!setvar' private external 'LIBRARY REXX cmdcontext_setVar'
::method '!dropvar' private external 'LIBRARY REXX cmdcontext_dropVar'
::method '!forward' unguarded external 'LIBRARY REXX cmdcontext_forward'

-- r[class.commandcontext.valid]
::method isValid external 'LIBRARY REXX cmdcontext_isValid'

-- r[class.commandcontext.isredirected]
::method isRedirected external 'LIBRARY REXX cmdcontext_isRedirected'

-- r[class.commandcontext.variables]
::method variables external 'LIBRARY REXX cmdcontext_variables'

-- r[class.commandcontext.name]: the name is read as the string that
-- `request` answers; what is no string is no name. An answer that is an
-- instance of a String subclass is read by its own characters
-- (r[class.commandcontext.deviation.109]).
::method '!varname' private
  use arg name
  if name~isInstanceOf:.Object(.string) then name = name~makeString:.string
  else name = name~request('String')
  if \name~isInstanceOf:.Object(.string) then raise syntax 93.985 array(arg(1))
  return name~makeString:.string

-- The text of a variable that has no value: its name in upper case, with
-- the tail of a compound name resolved.
::method '!derivedname' private
  use arg name
  name = name~upper
  p = name~pos('.')
  if p = 0 | p = name~length then return name
  derived = name~left(p)
  rest = name~substr(p + 1)
  do forever
    q = rest~pos('.')
    if q = 0 then do
      part = rest
      rest = ''
    end
    else do
      part = rest~left(q - 1)
      rest = rest~substr(q + 1)
    end
    if part \== '' & \part~left(1)~datatype('W') then part = self~getVar(part)~string
    derived = derived || part
    if q = 0 then leave
    derived = derived || '.'
  end
  return derived

-- r[class.commandcontext.getvar]
::method getVar
  use strict arg name
  name = self~!varname(name)
  if self~!hasvar(name) then return self~!getvar(name)
  return self~!derivedname(name)

::method '[]'
  use strict arg name
  return self~getVar(name)

-- r[class.commandcontext.hasvar]
::method hasVar
  use strict arg name
  return self~!hasvar(self~!varname(name))

-- r[class.commandcontext.setvar]
::method setVar
  use strict arg name, value
  self~!setvar(self~!varname(name), value)

::method '[]='
  use strict arg value, name
  self~!setvar(self~!varname(name), value)

-- r[class.commandcontext.dropvar]
::method dropVar
  use strict arg name
  self~!dropvar(self~!varname(name))

-- r[class.commandcontext.input]
::method input
  expose cself inStream
  if inStream \== .nil then return inStream
  if \ ('' || self~isRedirected('Input')) then raise syntax 98.955 array('INPUT', 'Input')
  inStream = .CommandInput~new(cself)
  return inStream

-- r[class.commandcontext.output]
::method output
  expose cself outStream
  if outStream \== .nil then return outStream
  if \ ('' || self~isRedirected('Output')) then raise syntax 98.955 array('OUTPUT', 'Output')
  outStream = .CommandOutput~new(cself, 'O')
  return outStream

-- r[class.commandcontext.error]
::method error
  expose cself errStream
  if errStream \== .nil then return errStream
  if \ ('' || self~isRedirected('Error')) then raise syntax 98.955 array('ERROR', 'Error')
  errStream = .CommandOutput~new(cself, 'E')
  return errStream

-- The interpreter sends this when the handler returns: text the output
-- streams still keep is written (r[class.commandoutput.pending]).
::method finish
  expose outStream errStream
  if outStream \== .nil then outStream~flush
  if errStream \== .nil then errStream~flush

-- r[class.commandcontext.raise], r[class.commandcontext.raise.syntax],
-- r[class.commandcontext.raise.once]
::method raise
  expose pending
  use strict arg condition, rc, description = .nil, additional = .nil
  self~!check
  if pending \== .nil then raise syntax 98.957
  if condition~isInstanceOf:.Object(.string) then given = condition~makeString:.string
  else given = condition~request('String')
  if \given~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  kind = space(translate(given, ' ', '09'x), 1)~upper
  wordcount = kind~words
  select
    when wordcount = 1 & 'ERROR FAILURE HALT LOSTDIGITS NOMETHOD NOSTRING NOTREADY NOVALUE'~wordpos(kind) > 0 then nop
    when wordcount = 2 & kind~word(1) == 'USER' then nop
    when kind == 'SYNTAX' then do
      if arg(4, 'E') then raise syntax 93.902 array(3)
      -- The second form: `description` holds `additional`.
      -- The number is major * 1000 + minor, as the interpreter reads it.
      if rc~isInstanceOf:.Object(.string) then text = rc~makeString:.string
      else text = rc~request('String')
      if \text~isInstanceOf:.Object(.string) then raise syntax 93.986 array(2, rc)
      text = text~makeString:.string
      parse value text with major '.' minor
      if text~countStr('.') \= 1 then raise syntax 93.986 array(2, text)
      if major == '' | verify(major, '0123456789') > 0 then raise syntax 93.986 array(2, text)
      if minor == '' | verify(minor, '0123456789') > 0 then raise syntax 93.986 array(2, text)
      major = major~strip('L', '0')
      minor = minor~strip('L', '0')
      if major == '' | major~length > 2 then raise syntax 93.986 array(2, text)
      if minor == '' | minor~length > 3 then raise syntax 93.986 array(2, text)
      number = major * 1000 + minor
      if description == .nil then description = .array~new
      -- read as the value of an IF (r[expr.logical.truth]), with `\`'s 34.901
      else if \ ('' || description~isA(.array)) then description = .array~of(description)
      -- an object that answers true but is no Array is one value too
      else if \ description~isInstanceOf:.Object(.array) then description = .array~of(description)
      pending = .array~of('SYNTAX', number, .nil, description)
      return rc
    end
    otherwise raise syntax 93.979 array(given)
  end
  pending = .array~of(kind, rc, description, additional)
  return rc

-- r[class.commandcontext.raiseerror]
::method raiseError
  use strict arg rc
  return self~raise('ERROR', rc)

-- r[class.commandcontext.raisefailure]
::method raiseFailure
  use strict arg rc
  return self~raise('FAILURE', rc)


-- r[class.commandinput.creation]: `q` holds the lines still to come and is
-- shared with a copy, so that the two read one text; `buf` is the line that
-- has been partly read, which a copy has its own record of.
::class "CommandInput" public inherit InputStream

::method init
  expose cself q buf
  use strict arg cself
  q = .queue~new
  buf = ''

::method '!readline' private external 'LIBRARY REXX cmdcontext_lineIn'

-- Takes the next line of the command's input into the queue and answers its
-- length with the line end, or 0 when the input is all taken. Asking the
-- command is also how a stream finds out that its command is over: then the
-- stream raises SYNTAX 98.954. Text that is already in `q` or `buf` is read
-- without asking (r[class.commandinput.valid]).
::method '!nextline' private
  expose q
  line = self~!readline
  if line == .nil then return 0
  q~queue(line)
  return line~length + 1

-- r[class.commandinput.linein]
::method lineIn
  expose q buf
  use arg line, count
  if arg() > 2 then raise syntax 93.902 array('LINEIN', 2)
  if arg(1, 'E') then raise syntax 93.963 array('LINEIN', 1)
  if \arg(2, 'E') then count = 1
  else count = self~!countvalue(count)
  if count \== '1' & count \== '0' then raise syntax 93.963 array('LINEIN', 2)
  if count == '0' then return ''
  if buf == '' & q~items = 0 then self~!nextline
  if buf \== '' then do
    rest = buf~left(buf~length - 1)
    buf = ''
    return rest
  end
  if q~items = 0 then raise notready return ''
  return q~pull

::method '!countvalue' private external 'LIBRARY REXX cmdinput_countValue'

-- r[class.commandinput.charin]
::method charIn
  expose q buf
  use arg start, count
  if arg() > 2 then raise syntax 93.902 array('CHARIN', 2)
  if arg(1, 'E') then raise syntax 93.963 array('CHARIN', 1)
  if \arg(2, 'E') then count = 1
  else do
    count = self~!countvalue(count)
    if \datatype(count, 'N') then raise syntax 40.11 array('CHARIN', 2, count)
    if \datatype(count, 'W') | count < 0 then raise syntax 93.923 array('CHARIN', 2, count)
  end
  if count = 0 then return ''
  -- Enough text is in hand before any is taken, so that a command that is
  -- over refuses the read whole, with the text left as it was.
  have = buf~length
  do line over q
    have = have + line~length + 1
  end
  do while have < count
    more = self~!nextline
    if more = 0 then leave
    have = have + more
  end
  out = ''
  do while count > 0
    if buf == '' then do
      if q~items = 0 then leave
      buf = q~pull || '0a'x
    end
    take = min(count, buf~length)
    out = out || buf~left(take)
    buf = buf~substr(take + 1)
    count = count - take
  end
  if out == '' then raise notready return ''
  return out

-- r[class.commandinput.lines]
::method lines
  expose q buf
  if buf \== '' | q~items > 0 then return 1
  if self~!nextline > 0 then return 1
  return 0

-- r[class.commandinput.chars]
::method chars
  expose q buf
  if buf \== '' then return buf~length
  if q~items = 0 then if self~!nextline = 0 then return 0
  return q~peek~length + 1


-- r[class.commandoutput.creation]: `which` is `O` for the output and `E` for
-- the error output; `kept` is the text of a line that is not finished.
::class "CommandOutput" public inherit OutputStream

::method init
  expose cself which kept
  use strict arg cself, which
  kept = ''

::method '!write' private external 'LIBRARY REXX cmdcontext_write'

-- r[class.commandoutput.lineout]
::method lineOut
  expose which kept
  use arg string
  if arg() > 1 then raise syntax 93.902 array('LINEOUT', 1)
  if arg(1, 'E') then do
    if string~isInstanceOf:.Object(.string) then text = kept || string~makeString:.string
    else text = kept || string~string
  end
  else do
    if kept == '' then return 0
    text = kept
  end
  self~!write(which, text)
  kept = ''
  return 0

-- r[class.commandoutput.charout]
::method charOut
  expose which kept
  use arg string, position
  if arg() > 2 then raise syntax 93.902 array('CHAROUT', 2)
  if arg(2, 'E') then raise syntax 93.963 array('CHAROUT', 2)
  if \arg(1, 'E') then return 0
  if string~isInstanceOf:.Object(.string) then text = kept || string~makeString:.string
  else text = kept || string~string
  p = text~lastPos('0a'x)
  if p = 0 then do
    kept = text
    return 0
  end
  head = text~left(p - 1)
  kept = text~substr(p + 1)
  do forever
    q = head~pos('0a'x)
    if q = 0 then do
      self~!write(which, head)
      leave
    end
    self~!write(which, head~left(q - 1))
    head = head~substr(q + 1)
  end
  return 0

-- r[class.commandoutput.flush]
::method flush
  expose which kept
  if kept == '' then return
  self~!write(which, kept)
  kept = ''

-- r[class.commandoutput.close]
::method close
  expose which kept
  if kept == '' then return
  self~!write(which, kept)
  kept = ''


-- r[class.nativecommandhandler.creation]
::class "NativeCommandHandler" public inherit CommandHandler

-- r[class.nativecommandhandler.creation]: a program makes none.
::method new class private
  forward class (super)

-- r[class.nativecommandhandler.name]
::method name
  expose name
  return name

-- r[class.nativecommandhandler.kind]
::method kind external 'LIBRARY REXX cmdnative_kind'

-- r[class.nativecommandhandler.command]
::method command unguarded
  use strict arg command, caller
  return caller~!forward(self, command)
