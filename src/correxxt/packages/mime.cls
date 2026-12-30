/*----------------------------------------------------------------------------*/
/* mime.cls: MIME message parts.                                              */
/*                                                                            */
/* Written for this crate from the extension's documented behaviour;          */
/* its line numbers are its own (Deviation 89).                               */
/*----------------------------------------------------------------------------*/

/* The header lines both classes write after their Content-Type, each only    */
/* where its value is not the null string.                                    */
::routine headers
  use arg encoding, id, description, disposition
  crlf = '0d0a'x
  text = ''
  if encoding \== '' then
    text = text || 'Content-Transfer-Encoding:' encoding || crlf
  if id \== '' then
    text = text || 'Content-ID:' id || crlf
  if description \== '' then
    text = text || 'Content-Description:' description || crlf
  if disposition \== '' then
    text = text || 'Content-Disposition:' disposition || crlf
  return text

/* The string of value, the header value called name. Raises SYNTAX 88.940    */
/* where a carriage return or a line feed in it does not fold the header, so  */
/* that no value starts a header of its own (r[rxsock.mime.headers]).         */
::routine headerValue
  use arg name, value
  value = value~string
  /* A fold becomes a letter, not nothing: the characters around it must not   */
  /* join to another fold.                                                     */
  text = value~changeStr('0d0a20'x, 'f')~changeStr('0d0a09'x, 'f')
  at = text~verify('0d0a'x, 'M')
  if at > 0 then raise syntax 88.940 array (name, -
    'a carriage return or a line feed', "'"text~subChar(at)~c2x"'X")
  return value


::class mimepart public

::constant crlf '0d0a'x

::attribute type get
::attribute type set
  expose type
  use strict arg value
  type = headerValue('type', value)
::attribute encoding get
::attribute encoding set
  expose encoding
  use strict arg value
  encoding = headerValue('encoding', value)
::attribute id get
::attribute id set
  expose id
  use strict arg value
  id = headerValue('id', value)
::attribute description get
::attribute description set
  expose description
  use strict arg value
  description = headerValue('description', value)
::attribute disposition get
::attribute disposition set
  expose disposition
  use strict arg value
  disposition = headerValue('disposition', value)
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
  type = headerValue('type', type)
  encoding = ''
  id = ''
  description = ''
  disposition = ''
  content = ''
  pending = .nil

/* The line is stored as it is given: the SMTP client doubles a period that  */
/* starts a line as it sends the message (r[rxsock.smtp.lines]).              */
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
  expose type encoding id description disposition
  text = 'MIME-Version: 1.0' || self~crlf
  if type \== '' then
    text = text || 'Content-Type:' type || self~crlf
  return text || headers(encoding, id, description, disposition) || self~crlf -
    || self~content:.mimepart || self~crlf


::class mimemultipart public

::constant crlf '0d0a'x

::attribute type get
::attribute type set
  expose type
  use strict arg value
  type = headerValue('type', value)
::attribute encoding get
::attribute encoding set
  expose encoding
  use strict arg value
  encoding = headerValue('encoding', value)
::attribute id get
::attribute id set
  expose id
  use strict arg value
  id = headerValue('id', value)
::attribute description get
::attribute description set
  expose description
  use strict arg value
  description = headerValue('description', value)
::attribute disposition get
::attribute disposition set
  expose disposition
  use strict arg value
  disposition = headerValue('disposition', value)

::method init
  expose type encoding id description disposition parts
  /* The rxsock book's optional type.                                         */
  use strict arg type = 'multipart/mixed'
  type = headerValue('type', type)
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
  expose type encoding id description disposition parts
  boundary = '===ooRexx=Mime=Part===' || c2x(date('B') || time('L')) || '=='
  text = 'MIME-Version: 1.0' || self~crlf
  text = text || 'Content-Type:' type || '; boundary="' || boundary || '"' || self~crlf
  text = text || headers(encoding, id, description, disposition) || self~crlf
  if parts~items = 0 then return text
  /* Append each part once rather than repeatedly joining the growing prefix.
     Keep the concatenations of each part, including their string coercions. */
  buffer = .MutableBuffer~new(text)
  do part over parts
    buffer~append('--' || boundary || self~crlf || part~string || self~crlf)
  end
  return buffer~append('--' || boundary || '--' || self~crlf)~string
