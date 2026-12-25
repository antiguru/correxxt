/*----------------------------------------------------------------------------*/
/* streamsocket.cls: a stream over a connected Socket.                        */
/*                                                                            */
/* Written for this crate from the extension's documented behaviour;          */
/* its line numbers are its own (Deviation 89).                               */
/*----------------------------------------------------------------------------*/

::requires 'socket.cls'

::class 'StreamSocket' public subclass InputOutputStream

/* socket: the Socket; host and port: where it connects; bufsize: the most   */
/* one read takes; buffer: what has arrived and not been read; state and     */
/* descr: the stream's state and description; isOpen: whether it is open.    */
::method init
  expose socket host port bufsize buffer state descr isOpen
  buffer = ''
  state = 'READY'
  descr = ''
  if arg() = 1 then do
    use strict arg socket
    if \socket~isA(.Socket) then
      raise syntax 93.914 array(1, 'a Socket class instance', socket)
    bufsize = 4096
    isOpen = .true
    /* With no peer, getPeerName answers .nil, and its ADDRESS raises 97.1. */
    peer = socket~getPeerName
    host = peer~address
    port = peer~port
    return
  end
  use strict arg host, port, bufsize = 4096
  if \datatype(bufsize, 'W') then raise syntax 93.923 array(bufsize)
  if bufsize < 0 then raise syntax 93.923 array(bufsize)
  isOpen = .false
  socket = .Socket~new
  if socket~errno \= 0 then do
    state = 'ERROR'
    raise syntax 48.001 array('socket (' || socket~errno || ')')
  end

::method open
  expose socket host port state descr isOpen
  if isOpen then do
    state = 'READY'
    descr = ''
    return 'READY:'
  end
  if socket~connect(.InetAddress~new(host, port)) \= 0 then do
    state = 'NOTREADY'
    descr = socket~errno
    return self~description
  end
  isOpen = .true
  state = 'READY'
  descr = ''
  return 'READY:'

::method description
  expose state descr
  return (state':' descr)~strip

::method state
  expose state
  return state

::method string
  expose host port
  return host':'port

::method chars
  expose isOpen
  return isOpen

::method lines
  expose isOpen
  return isOpen

/* The stream stays open: a later read or write does not reconnect. A close  */
/* that succeeds, of an open stream or of one never opened, is READY:.       */
::method close
  expose socket state descr isOpen
  if isOpen then do
    if socket~close = -1 then do
      state = 'ERROR'
      descr = socket~errno
      return self~description
    end
  end
  state = 'READY'
  descr = ''
  return 'READY:'

/* Whether the stream is open, opening it where it is not.                   */
::method ready private
  expose isOpen
  if isOpen then return .true
  return self~open == 'READY:'

/* Sends all of data, one send after another until none is left; answers    */
/* how many characters were sent, which is all of them unless a send failed. */
/* A send that fails makes the stream NOTREADY with the socket's errno; one  */
/* that succeeds makes it READY.                                             */
::method transmit private
  expose socket state descr
  use arg data
  total = data~length
  do while data \== ''
    sent = socket~send(data)
    if sent <= 0 then do
      state = 'NOTREADY'
      descr = socket~errno
      return total - data~length
    end
    data = data~substr(sent + 1)
  end
  state = 'READY'
  descr = ''
  return total

/* The count of characters written, the line end included: 0 where the       */
/* stream cannot be opened, which raises nothing. A failed write raises      */
/* NOTREADY.                                                                 */
::method lineOut
  use strict arg str = '', line = .nil
  if \self~ready then return 0
  line = str || '0d0a'x
  written = self~transmit(line)
  if written = line~length then return written
  raise notready array ('Socket') return (written)

/* Like lineOut, answering nothing and raising nothing.                      */
::method say
  use strict arg str
  if \self~ready then return
  self~transmit(str || '0d0a'x)

/* The count of characters written: 0 where the stream cannot be opened,     */
/* which raises nothing. A failed write raises NOTREADY.                     */
::method charOut
  use strict arg str = '', start = .nil
  if \self~ready then return 0
  if str == '' then return 0
  written = self~transmit(str)
  if written = str~length then return written
  raise notready array ('Socket') return (written)

/* Reads one block into the buffer; .false at end of file or on a failure.   */
::method fill private
  expose socket bufsize buffer
  data = socket~recv(bufsize)
  if data == .nil then return .false
  if data == '' then return .false
  buffer = buffer || data
  return .true

/* The end of the data: the stream becomes NOTREADY with the socket's errno. */
::method ended private
  expose socket state descr
  state = 'NOTREADY'
  descr = socket~errno

/* The stream is opened before the arguments are looked at; one that cannot */
/* be opened answers the null string and raises nothing. A line ends at LF,  */
/* a CR before it dropped; what is left at the end of the connection is the  */
/* last line, a CR at its end dropped; after it, the null string and         */
/* NOTREADY.                                                                  */
::method lineIn
  expose buffer state
  if \self~ready then return ''
  use strict arg line = .nil, count = 1
  if count = 0 then return ''
  if count > 1 then raise syntax 93.908 array(2, 1)
  if state == 'NOTREADY' then raise notready array ('Socket') return ''
  do while buffer~pos('0a'x) = 0
    if \self~fill then do
      if buffer == '' then do
        self~ended
        raise notready array ('Socket') return ''
      end
      line = buffer
      buffer = ''
      if line~right(1) == '0d'x then return line~left(line~length - 1)
      return line
    end
  end
  parse var buffer line '0a'x buffer
  if line~right(1) == '0d'x then return line~left(line~length - 1)
  return line

/* Opened as lineIn is. Where the connection ends before length characters  */
/* have come, those that have are the answer, and NOTREADY is raised.        */
::method charIn
  expose buffer state
  if \self~ready then return ''
  use strict arg start = .nil, length = 1
  if datatype(length, 'W') then
    if length < 0 then raise syntax 93.906 array(2, length)
  if length = 0 then return ''
  if state == 'NOTREADY' then raise notready array ('Socket') return ''
  do while buffer~length < length
    if \self~fill then do
      chars = buffer
      buffer = ''
      self~ended
      raise notready array ('Socket') return (chars)
    end
  end
  chars = buffer~left(length)
  buffer = buffer~substr(length + 1)
  return chars

::method arrayIn
  raise syntax 93.963

::method arrayOut
  raise syntax 93.963

::method position
  raise syntax 93.963
