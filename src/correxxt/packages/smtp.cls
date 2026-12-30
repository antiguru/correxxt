/*----------------------------------------------------------------------------*/
/* smtp.cls: an SMTP client over streamsocket.cls.                            */
/*                                                                            */
/* Written for this crate from the extension's documented behaviour;          */
/* its line numbers are its own (Deviation 89).                               */
/*----------------------------------------------------------------------------*/

::requires 'mime.cls'
::requires 'streamsocket.cls'


::class smtpmsg public

::attribute from
::attribute subject

::method init
  expose from subject recipients content
  use strict arg
  from = ''
  subject = ''
  recipients = .array~new
  content = ''

::method content
  expose content
  return content~string

::method 'content='
  expose content
  use strict arg value
  if \(value~isA(.mimepart) | value~isA(.mimemultipart) | value~isA(.String)) then
    raise syntax 93.948 array('MIMEPART', 'MIMEMULTIPART')
  content = value

::method addRecipient
  expose recipients
  use strict arg recipient
  recipients~append(recipient)

::method recipients
  expose recipients
  return recipients


::class smtp public

::attribute authid
::attribute cmdresponse
::attribute debug
::attribute password
::attribute response
::attribute smtperrno

/* The local host's name, as SockGetHostName answers it, which EHLO sends.  */
/* The rxsock book gives no way to set it (Deviation 219).                    */
::method localhost
  expose localhost
  use strict arg
  return localhost

/* smtperrno is the null string until a command has been answered.          */
::method init
  expose smtperrno
  use strict arg
  smtperrno = ''
  self~reset

/* The defaults init and logoff set. smtperrno is not one of them.           */
::method reset private
  expose authid password response cmdresponse debug host port localhost
  authid = ''
  password = ''
  response = ''
  cmdresponse = .array~new
  debug = .false
  host = ''
  port = 25
  localhost = .Socket~gethostname

/* Reads a reply, every line of it, into cmdresponse; answers its lines.     */
/* response is the text after the code of its last line (Deviation 220).     */
::method reply private
  expose stream cmdresponse response
  lines = .array~new
  line = stream~lineIn
  cmdresponse~append(line)
  lines~append(line)
  do while line~substr(4, 1) == '-'
    line = stream~lineIn
    cmdresponse~append(line)
    lines~append(line)
  end
  response = line~substr(5)
  return lines

/* Sends a command and checks its reply's first digit against expected.     */
::method transact private
  expose stream cmdresponse smtperrno debug
  use arg command, expected
  cmdresponse~append(command)
  stream~lineOut(command)
  lines = self~reply
  last = lines~lastItem
  smtperrno = last~left(3)
  if last~left(1) == expected then return .true
  if debug \= .false then
    do line over lines
      say 'Error: unexpected response:' line
    end
  return .false

/* An authid or password left out is the null string, not the one set before. */
::method connect
  expose stream host port authid password localhost debug
  use strict arg target, authid = '', password = ''
  parse var target host ':' port
  if port == '' then port = 25
  if \datatype(port, 'W') then return -1
  stream = .StreamSocket~new(host, port)
  if stream~open \== 'READY:' then return -1
  self~reply
  if \self~transact('EHLO' localhost, 2) then return -1
  types = ''
  do line over self~cmdresponse
    if line~substr(5, 4) == 'AUTH' then do
      types = line~substr(5)
      leave
    end
  end
  if types~pos('LOGIN') = 0 then return 0
  if \self~transact('AUTH LOGIN', 3) then do
    if debug \= .false then say 'AUTH LOGIN failed on' host
    return -1
  end
  if \self~transact(authid~encodeBase64, 3) then do
    if debug \= .false then say 'AUTH LOGIN authid rejected on' host
    return -1
  end
  if \self~transact(password~encodeBase64, 2) then do
    if debug \= .false then say 'AUTH LOGIN password rejected on' host
    return -1
  end
  return 0

/* A from, a recipient or a subject with a carriage return or a line feed in */
/* it would end its command or header line early, so that the rest became    */
/* commands or headers of its own; such a message raises SYNTAX 88.940 and   */
/* is sent no part of. A subject may be folded (r[rxsock.smtp.lines]).       */
::method send
  expose stream debug
  use strict arg msg
  if \msg~isA(.smtpmsg) then
    raise syntax 93.948 array(1, 'SMTPMsg')
  recipients = msg~recipients
  call oneLine 'from', msg~from
  do recipient over recipients
    call oneLine 'recipient', recipient
  end
  call oneLine 'subject', msg~subject, .true
  if \self~transact('MAIL FROM:' || msg~from, 2) then return -1
  do recipient over recipients
    if \self~transact('RCPT TO:' recipient, 2) then return -1
  end
  if \self~transact('DATA', 3) then return -1
  stream~lineOut('From:' msg~from)
  count = recipients~items
  do i = 1 to count
    line = recipients[i]
    if i < count then line = line || ','
    if i = 1 then stream~lineOut('To:' line)
    else stream~lineOut('    ' || line)
  end
  stream~lineOut('Subject:' msg~subject)
  call data stream, msg~content
  stream~lineOut('.')
  lines = self~reply
  if lines~lastItem~left(1) == '2' then return 0
  if debug \= .false then say 'Error: message not accepted:' lines~lastItem
  return -1

::method logoff
  expose stream
  use strict arg
  stream~lineOut('QUIT')
  stream~close
  self~reset
  return 0


/* Writes text, the content of a message, to stream as lines of DATA: each    */
/* carriage return, line feed or pair of them ends a line, and a line that    */
/* starts with a period gets a second one, so that no line of the content     */
/* ends the message (r[rxsock.smtp.lines]). A line end is                     */
/* written after the last line too, also where the text ends with one.        */
::routine data
  use arg stream, text
  text = text~changeStr('0d0a'x, '0a'x)~translate('0a'x, '0d'x)
  start = 1
  do forever
    at = text~pos('0a'x, start)
    if at = 0 then line = text~substr(start)
    else line = text~substr(start, at - start)
    if line~left(1) == '.' then line = '.' || line
    stream~lineOut(line)
    if at = 0 then leave
    start = at + 1
  end

/* Raises SYNTAX 88.940 where value's string, the argument called name, has a */
/* carriage return or a line feed in it. With folds true, one that folds a    */
/* header, before a blank or a tab, is allowed.                               */
::routine oneLine
  use arg name, value, folds = .false
  text = '' || value
  /* A letter for a fold, so that what is around it does not join to another. */
  if folds then text = text~changeStr('0d0a20'x, 'f')~changeStr('0d0a09'x, 'f')
  at = text~verify('0d0a'x, 'M')
  if at > 0 then raise syntax 88.940 array (name, -
    'a carriage return or a line feed', "'"text~subChar(at)~c2x"'X")
