/* The evidence for each `LIBRARY REXX` entry point's `Receiver` flag
   (library_checks/tests.rs). Each line `@@ entry | A | B` sends one
   statement that reaches the entry to two receivers of the entry's class,
   A and B, that differ in their state, with the same arguments: an entry
   that reads its receiver answers differently for the two, and one that
   reads only its arguments answers the same, though B may be an object whose
   init never ran. Where the entry writes the receiver rather than reading it,
   the statement answers whether that write changed what a later read sees.
   Each A and B is an instance of a subclass that inherits `prober`, so that
   the statement, a method of `prober`, reaches private methods from `self`;
   the command contexts and the native handler, which a program cannot
   subclass into existence, are sent the public methods that reach them.
   `@DIR@` is an empty directory the test makes. */
dir = '@DIR@'
.local~fa = dir'/a.txt'; .local~fb = dir'/b.txt'; .local~dir = dir
call lineout .fa, 'abc'; call lineout .fa
call charout .fb, 'defgh'||'0a'x||'ij'||'0a'x; call charout .fb
.file~new(.fb)~lastModified = .dateTime~new(2020, 1, 1)
.local~made = .directory~new

a = make('STREAM', .fa); b = make('STREAM', .fb); call t 'stream_init', a, b
a = make('STREAM', 'STDIN'); b = make('STREAM', .fa); call t 'std_set', a, b
a = make('STREAM', .fa); b = make('STREAM', 'HANDLE:0'); call t 'handle_set', a, b
do e over 'query_exists', 'query_size', 'query_time', 'query_handle', 'query_streamtype', -
    'stream_state', 'stream_description', 'stream_chars', 'stream_lines', 'stream_linein', -
    'stream_charin', 'stream_close', 'qualify', 'stream_query_position', 'stream_arrayin'
  a = make('STREAM', .fa); a~open('READ'); b = make('STREAM', .fb); call t e, a, b
end
a = make('STREAM', .fa); b = make('STREAM', .dir); call t 'stream_open', a, b
a = make('STREAM', .fa); a~open('READ'); b = makeu('STREAM'); call t 'stream_uninit', a, b
a = make('STREAM', .fa); a~open('READ'); b = make('STREAM', .fb); b~open('READ'); b~charIn
call t 'stream_position', a, b
do e over 'stream_charout', 'stream_lineout'
  a = make('STREAM', .dir'/w.txt'); a~open('WRITE REPLACE'); b = make('STREAM', .dir); call t e, a, b
end
a = make('STREAM', .dir'/f1.txt'); a~open('WRITE REPLACE'); a~charOut('zz')
b = make('STREAM', .dir'/f2.txt'); b~open('WRITE REPLACE'); call t 'stream_flush', a, b

do e over 'rexx_queue_queue', 'rexx_push_queue', 'rexx_query_queue', 'rexx_pull_queue', -
    'rexx_linein_queue', 'rexx_clear_queue'
  -- A named queue needs the queue service, which a test may lack.
  .rexxqueue~new~empty; .rexxqueue~new~queue('a1')
  a = make('REXXQUEUE', 'SESSION'); b = makeu('REXXQUEUE'); call t e, a, b
end
a = make('REXXQUEUE', 'SESSION'); b = makeu('REXXQUEUE'); call t 'correxxt_queue_name', a, b

do e over 'correxxt_file_string', 'file_qualify', 'file_exists', 'file_isFile', 'file_isDirectory', -
    'file_isHidden', 'file_length', 'file_can_read', 'file_can_write', 'this_file_case_sensitive', -
    'file_get_last_modified', 'file_get_last_accessed', 'file_list', 'file_delete_directory', -
    'file_delete_file', 'file_make_dir', 'file_set_read_only', 'file_set_writable', 'file_rename', -
    'file_set_last_modified', 'file_set_last_accessed', 'file_separator', 'file_path_separator'
  a = make('FILE', .fa); b = makeu('FILE'); call t e, a, b
end

a = make('SUPPLIER', .array~of(1, 2), .array~of(3, 4)); a~allItems
b = make('SUPPLIER', .array~of(5), .array~of(6)); call t 'correxxt_supplier_collected', a, b
a = make('SUPPLIER', .array~of(1), .array~of(2)); b = makeu('SUPPLIER'); call t 'correxxt_supplier_check', a, b
s = .stream~new(.fa); s~open('READ'); .local~sa = s
a = make('STREAMSUPPLIER', .sa); b = makeu('STREAMSUPPLIER'); call t 'correxxt_stream_mid_line', a, b
a = make('LOCALSERVER'); b = makeu('LOCALSERVER'); call t 'correxxt_standard_stream', a, b
a = make('COMMANDINPUT', 'h1'); b = makeu('COMMANDINPUT'); call t 'cmdinput_countValue', a, b

call u 'cmdnative_kind', .commandhandler~handler('system'), .nx~make

-- Two contexts live at once: the outer command's, whose variables are this
-- program's, and the inner command's, whose variables are the handler's. A
-- context's output reaches its array when its command is over, so where the
-- writes of forward and write went is read here, after both are.
.local~arrA = .array~new; .local~arrB = .array~new; .local~fseq = 0; .local~wseq = 0
.commandHandler~register('SPEC_RECEIVERS', .handler~new)
address spec_receivers 'stale'
onlyMain = 1; a = 1
address spec_receivers 'outer' with input using (.array~of('in1')) output using (.arrA) error using (.array~new)
say '@@ cmdcontext_forward | ok' landed('F1') '| ok' landed('F2')
say '@@ cmdcontext_write | ok' landed('W1') '| ok' landed('W2')
x = .commandHandler~deregister('SPEC_RECEIVERS')
exit

landed: procedure
  if .arrA~hasItem(arg(1)) then return 'outer'
  if .arrB~hasItem(arg(1)) then return 'inner'
  return 'nowhere'

make: procedure
  parse arg cname
  sub = .made[cname]
  if sub == .nil then do
    sub = .file~package~findClass(cname)~subclass('R_'cname)
    sub~inherit(.prober)
    -- A LocalServer keeps its streams out of .local.
    if cname == 'LOCALSERVER' then sub~define('INITINSTANCE', 'nop')
    .made[cname] = sub
  end
  return sub~sendWith('NEW', arg(2, 'a'))

-- An instance whose init never ran.
makeu: procedure
  parse arg cname
  sub = .file~package~findClass(cname)~subclass('U_'cname)
  sub~inherit(.prober)
  sub~define('INIT', 'nop')
  return sub~new

t: procedure
  use arg name, a, b
  say '@@' name '|' a~probe(name) '|' b~probe(name)
  return

::routine u
  use arg name, a, b
  r = .context~package~findRoutine('U.'name)
  say '@@' name '|' answer(r, a) '|' answer(r, b)

::routine answer
  use arg r, o
  signal on syntax
  x = r~call(o)
  if x~isA(.string) then return 'ok' x
  return 'ok' x~class~id
syntax: return 'SYNTAX' condition('o')~code

::class prober mixinclass object
::method probe
  signal on syntax
  x = self~send('E.'arg(1))
  if x~isA(.string) then return 'ok' x
  return 'ok' x~class~id
syntax: return 'SYNTAX' condition('o')~code

-- The stream's type once opened for reading.
::method 'E.type'
  self~open('READ'); r = self~'!QUERY_STREAMTYPE'; self~close; return r
::method 'E.try'
  signal on syntax
  return self~send(arg(1))
syntax: return 'SYNTAX' condition('o')~code

::method 'E.stream_init'
  q = self~qualify; self~'!C_STREAM_INIT'(.fb); return q \== self~qualify
::method 'E.std_set'
  self~'!C_STREAM_INIT'(self~string); t = self~'E.type'; self~'!STD_SET'; return t \== self~'E.type'
::method 'E.handle_set'
  t = self~'E.type'; self~'!HANDLE_SET'(0); return t \== self~'E.type'
::method 'E.stream_uninit'
  t = self~'E.try'('STATE'); self~uninit; return t \== self~'E.try'('STATE')
::method 'E.query_exists'
  return self~'!QUERY_EXISTS'~right(5)
::method 'E.query_size'
  return self~'!QUERY_SIZE'
::method 'E.query_time'
  return self~'!QUERY_TIME'
::method 'E.query_handle'
  return self~'!QUERY_HANDLE'~datatype
::method 'E.query_streamtype'
  return self~'!QUERY_STREAMTYPE'
::method 'E.stream_state'
  return self~state
::method 'E.stream_description'
  return self~description
::method 'E.stream_chars'
  return self~chars
::method 'E.stream_lines'
  return self~lines
::method 'E.stream_linein'
  return self~lineIn
::method 'E.stream_charin'
  return self~charIn
::method 'E.stream_close'
  return self~close
::method 'E.qualify'
  return self~qualify~right(5)
::method 'E.stream_query_position'
  return self~'!QUERY_POSITION'('READ CHAR')
::method 'E.stream_arrayin'
  a = .array~new; self~line_arrayIn(a); return a~items
::method 'E.stream_open'
  return self~open('READ')
::method 'E.stream_position'
  return self~position('+1')
::method 'E.stream_charout'
  return self~charOut('x')
::method 'E.stream_lineout'
  return self~lineOut('x')
::method 'E.stream_flush'
  n = .file~new(self~string)~length; self~flush; return .file~new(self~string)~length - n

-- A write is seen in the session queue, A's.
::method 'E.rexx_queue_queue'
  n = .rexxqueue~new~queued; self~queue('x'); return .rexxqueue~new~queued - n
::method 'E.rexx_push_queue'
  n = .rexxqueue~new~queued; self~push('x'); return .rexxqueue~new~queued - n
::method 'E.rexx_clear_queue'
  n = .rexxqueue~new~queued; self~empty; return n - .rexxqueue~new~queued
::method 'E.rexx_query_queue'
  return self~queued
::method 'E.rexx_pull_queue'
  return self~pull
::method 'E.rexx_linein_queue'
  return self~lineIn
::method 'E.correxxt_queue_name'
  return self~correxxt_queue_name('abc')

::method 'E.correxxt_file_string'
  return self~correxxt_string('abc')
::method 'E.file_qualify'
  return self~qualifyImpl(.fb)~right(5)
::method 'E.file_separator'
  return self~separator
::method 'E.file_path_separator'
  return self~pathSeparator
::method 'E.file_exists'
  return self~existsImpl(.fb)
::method 'E.file_isFile'
  return self~isFileImpl(.fb)
::method 'E.file_isDirectory'
  return self~isDirectoryImpl(.fb)
::method 'E.file_isHidden'
  return self~isHiddenImpl(.fb)
::method 'E.file_length'
  return self~lengthImpl(.fb)
::method 'E.file_can_read'
  return self~canReadImpl(.fb)
::method 'E.file_can_write'
  return self~canWriteImpl(.fb)
::method 'E.this_file_case_sensitive'
  return self~isCaseSensitiveImpl(.fb)
::method 'E.file_get_last_modified'
  return self~getLastModifiedImpl(.fb)
::method 'E.file_get_last_accessed'
  return self~getLastAccessedImpl(.fb)~datatype
::method 'E.file_list'
  return self~listImpl(.dir)~items
::method 'E.file_delete_directory'
  return self~deleteDir(.dir'/none/x')
::method 'E.file_delete_file'
  return self~deleteFile(.dir'/none/x')
::method 'E.file_make_dir'
  return self~makeDirImpl(.dir'/none/x')
::method 'E.file_set_read_only'
  self~setReadOnlyImpl(.dir'/none/x'); return 'done'
::method 'E.file_set_writable'
  self~setWritableImpl(.dir'/none/x'); return 'done'
::method 'E.file_rename'
  return self~renameToImpl(.dir'/none/x', .dir'/none/y')
::method 'E.file_set_last_modified'
  return self~setLastModifiedImpl(.dir'/none/x', .dateTime~new(2020, 1, 1)~fullDate)
::method 'E.file_set_last_accessed'
  return self~setLastAccessedImpl(.dir'/none/x', .dateTime~new(2020, 1, 1)~fullDate)

::method 'E.correxxt_supplier_collected'
  x = self~correxxt_collected; if x == .nil then return 'nil'; return x[1]~items
::method 'E.correxxt_supplier_check'
  self~correxxt_check; return 'done'
::method 'E.correxxt_stream_mid_line'
  return self~correxxt_mid_line(.sa)
::method 'E.correxxt_standard_stream'
  return self~correxxt_standardStream('STDOUT')~class~id
::method 'E.cmdinput_countValue'
  return self~'!COUNTVALUE'(3)

::routine 'U.cmdnative_kind'
  return arg(1)~kind
::routine 'U.cmdcontext_isValid'
  return arg(1)~isValid
::routine 'U.cmdcontext_check'
  return arg(1)~raise('ERROR', 3)
::routine 'U.cmdcontext_isRedirected'
  return arg(1)~isRedirected('Error')
::routine 'U.cmdcontext_hasVar'
  return arg(1)~hasVar('ONLYMAIN')
::routine 'U.cmdcontext_getVar'
  return arg(1)~getVar('A')
::routine 'U.cmdcontext_setVar'
  n = 'SETZ'; arg(1)~setVar(n, 1); r = .outer~hasVar(n); .outer~dropVar(n); .inner~dropVar(n); return r
::routine 'U.cmdcontext_dropVar'
  n = 'DROPZ'; .outer~setVar(n, 1); .inner~setVar(n, 1); arg(1)~dropVar(n); return .outer~hasVar(n)
::routine 'U.cmdcontext_variables'
  return arg(1)~variables~hasIndex('ONLYMAIN')
::routine 'U.cmdcontext_lineIn'
  return arg(1)~input~lineIn
::routine 'U.cmdcontext_forward'
  .local~fseq = .fseq + 1; t = 'F'.fseq
  arg(1)~'!FORWARD'(.commandhandler~handler('system'), 'echo' t)
::routine 'U.cmdcontext_write'
  .local~wseq = .wseq + 1; t = 'W'.wseq
  arg(1)~output~lineOut(t)

::class handler subclass commandHandler
::method command
  use arg command, ctx
  select
    when command == 'stale' then .local~stale = ctx
    when command == 'outer' then do
      .local~outer = ctx
      a = 2
      address spec_receivers 'inner' with input using (.array~of('in2')) output using (.arrB)
    end
    when command == 'inner' then do
      .local~inner = ctx
      -- A live context against one whose command is over.
      call u 'cmdcontext_isValid', ctx, .stale
      call u 'cmdcontext_check', ctx, .stale
      do e over 'isRedirected', 'hasVar', 'getVar', 'setVar', 'dropVar', 'variables', 'lineIn'
        call u 'cmdcontext_'e, .outer, .inner
      end
      do e over 'forward', 'write'
        r = .context~package~findRoutine('U.cmdcontext_'e)
        r~call(.outer); r~call(.inner)
      end
    end
  end
  return 0

-- A handler that stands for no native environment.
::class nx subclass NativeCommandHandler
::method make class
  return self~new
