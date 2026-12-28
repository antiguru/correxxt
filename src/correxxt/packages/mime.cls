/*----------------------------------------------------------------------------*/
/* mime.cls: MIME message parts.                                              */
/*                                                                            */
/* Written for this crate from the extension's documented behaviour;          */
/* its line numbers are its own (Deviation 89).                               */
/*----------------------------------------------------------------------------*/

/* The header lines both classes write after their Content-Type, each only    */
/* where its value is not the null string.                                    */
::routine headers
  use arg part
  crlf = '0d0a'x
  text = ''
  if part~encoding \== '' then
    text = text || 'Content-Transfer-Encoding:' oneLine(part~encoding) || crlf
  if part~id \== '' then
    text = text || 'Content-ID:' oneLine(part~id) || crlf
  if part~description \== '' then
    text = text || 'Content-Description:' oneLine(part~description) || crlf
  if part~disposition \== '' then
    text = text || 'Content-Disposition:' oneLine(part~disposition) || crlf
  return text

/* A header's value with each run of carriage returns and line feeds made     */
/* one blank, so that it starts no header of its own                          */
/* (r[rxsock.mime.headers.deviation.314]).                                    */
::routine oneLine
  use arg value
  value = '' || value
  if value~verify('0d0a'x, 'M') = 0 then return value
  /* Each run of carriage returns and line feeds becomes one blank, so that the
     value stays on its header's line and leaves no line of white space. */
  value = value~translate('0a'x, '0d'x)
  do while value~pos('0a0a'x) > 0
    value = value~changeStr('0a0a'x, '0a'x)
  end
  return value~changeStr('0a'x, ' ')


::class mimepart public

::constant crlf '0d0a'x

::attribute type
::attribute encoding
::attribute id
::attribute description
::attribute disposition
/* Keep a materialized prefix and an immutable chain of later lines. A copy
   of the part can share both safely; adding a line never changes an existing
   chain. Materialize only when a string is requested. */
::method content
  expose content pending
  use strict arg
  /* A subclass may omit INIT: the old getter then read CONTENT as an
     uninitialized variable. Do not try to walk an uninitialized chain. */
  if symbol('PENDING') \== 'VAR' then return content
  if pending == .nil then return content
  pieces = .Array~new
  node = pending
  do while node \== .nil
    pieces~append(node[1])
    node = node[2]
  end
  buffer = .MutableBuffer~new(content)
  do i = pieces~items to 1 by -1
    buffer~append(pieces[i])
  end
  content = buffer~string
  pending = .nil
  return content

::method init
  expose type encoding id description disposition content pending
  use strict arg type = 'text/plain'
  encoding = ''
  id = ''
  description = ''
  disposition = ''
  content = ''
  pending = .nil

/* The line is stored as it is given: the SMTP client doubles a period that  */
/* starts a line as it sends the message (r[rxsock.smtp.lines.deviation.314]). */
::method addContent
  expose content pending
  use strict arg line
  /* The previous content is read before line's string coercion and CRLF.
     Those sends may run code, so keep the snapshot the old join used. */
  oldContent = content
  oldPending = .nil
  if symbol('PENDING') == 'VAR' then oldPending = pending
  piece = '' || line || self~crlf
  content = oldContent
  pending = .Array~of(piece, oldPending)

::method string
  expose type
  text = 'MIME-Version: 1.0' || self~crlf
  if type \== '' then
    text = text || 'Content-Type:' oneLine(type) || self~crlf
  return text || headers(self) || self~crlf || self~content:.mimepart || self~crlf


::class mimemultipart public

::constant crlf '0d0a'x

::attribute type
::attribute encoding
::attribute id
::attribute description
::attribute disposition

::method init
  expose type encoding id description disposition parts
  /* The rxsock book's optional type.                                         */
  use strict arg type = 'multipart/mixed'
  encoding = ''
  id = ''
  description = ''
  disposition = ''
  parts = .array~new

::method addPart
  expose parts
  use strict arg part
  if \part~isA(.mimepart) then
    raise syntax 93.948 array('MIMEPART')
  parts~append(part)

/* Unlike a part's, the Content-Type line is written also where the type is   */
/* the null string, since it carries the boundary                             */
/* (r[rxsock.mime.multipart.string]).                                         */
::method string
  expose type parts
  boundary = '===ooRexx=Mime=Part===' || c2x(date('B') || time('L')) || '=='
  text = 'MIME-Version: 1.0' || self~crlf
  text = text || 'Content-Type:' oneLine(type) || '; boundary="' || boundary || '"' || self~crlf
  text = text || headers(self) || self~crlf
  if parts~items = 0 then return text
  /* Append each part once rather than repeatedly joining the growing prefix.
     Keep the concatenations of each part, including their string coercions. */
  buffer = .MutableBuffer~new(text)
  do part over parts
    buffer~append('--' || boundary || self~crlf || part~string || self~crlf)
  end
  return buffer~append('--' || boundary || '--' || self~crlf)~string
