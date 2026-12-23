/*----------------------------------------------------------------------------*/
/* checksum.cls: checksums of strings, files, streams and collections.        */
/*                                                                            */
/* Written for this crate from the package's documented behaviour; its line   */
/* numbers are its own (Deviation 89).                                        */
/*----------------------------------------------------------------------------*/

/* An algorithm is a private subclass that has the class methods START, the   */
/* checksum of no data, and STEP, a checksum with one more string, and whose  */
/* name is in NAMES.                                                          */
::class "Checksum" public

::method names class private unguarded
  return .Array~of('CRC32')

::method "[]" class unguarded
  use strict arg name
  name = name~request('String')
  if \self~names~hasItem(name~upper) then
    raise syntax 93.914 array (1, self~names~toString('L', ', '), name)
  return .context~package~findClass(name)

::method algorithms class unguarded
  use strict arg
  return self~names

/* The name of an algorithm as a message is the same as in brackets.          */
::method unknown class unguarded
  use arg message, arguments
  if self == .Checksum, arg(1, 'e'), arg(2, 'e'), arguments~items = 0, -
    self~names~hasItem(message) then return self[message]
  raise syntax 97.1 array (self, message)

::method new class unguarded
  if self~start == '' then raise syntax 98.989 array (self~id)
  forward class (super)

::method for class unguarded
  if self~start == '' then raise syntax 98.989 array (self~id)
  sum = self~new
  forward to (sum) message ('append') continue
  return sum~string

/* This class has no algorithm of its own.                                    */
::method start class package unguarded
  return ''

::method init
  expose value
  use strict arg
  self~init:super
  value = self~class~start

::method reset
  expose value
  use strict arg
  value = self~class~start

::method string
  expose value
  use strict arg
  return value

/* The value changes only once all of the data was read without an error.     */
::method append
  expose value
  sum = value
  do position = 1 to arg()
    if arg(position, 'O') then raise syntax 93.903 array (position)
    sum = self~add(sum, arg(position), position, .IdentityTable~new)
  end
  value = sum
  return self

/* SUM with the data of ITEM, which the argument POSITION is or holds. OUTER  */
/* has the collections that ITEM is inside of.                                */
::method add private
  use strict arg sum, item, position, outer
  select
    when item~isA(.String) then return self~class~step(sum, item~makeString)
    when item~isA(.MutableBuffer) then return self~class~step(sum, item~string)
    when item~isA(.File) then
      return self~addStream(sum, .Stream~new(item~absolutePath))
    when item~isA(.Stream) then return self~addStream(sum, item)
    when item~isA(.InputStream) | item~isA(.Monitor) then
      return self~addInput(sum, item)
    when item~isA(.Stem) then items = stemItems(item)
    when item~isA(.OrderedCollection) then items = item~makeArray
    when \item~isA(.Collection), item~hasMethod('makeArray') then do
      items = item~makeArray
      if .nil == items then call wrongClass item, position
    end
    otherwise call wrongClass item, position
  end
  if outer~hasIndex(item) then raise syntax 93.988 array (position)
  outer[item] = .true
  do part over items
    sum = self~add(sum, part, position, outer)
  end
  outer~remove(item)
  return sum

/* CHARS is 0 for a stream that is open for writing only, so for a Stream     */
/* the reading itself tells whether there is an error.  Whatever happens, the */
/* stream is closed in the end.                                               */
::method addStream private
  use strict arg sum, stream
  if stream~state == 'UNKNOWN' then do
    answer = stream~open('read')
    if answer \== 'READY:' then
      raise syntax 98.999 array (stream~qualify, answer)
  end
  sum = self~addInput(sum, stream, .false)
  state = stream~state
  description = stream~description
  stream~close
  if state == 'ERROR' then
    raise syntax 98.974 array (stream~qualify, description)
  return sum

/* SUM with all that INPUT still has.  CHARS is asked before each piece only  */
/* where COUNTED is true.                                                     */
::method addInput private
  use strict arg sum, input, counted = .true
  do forever
    if counted, input~chars <= 0 then return sum
    piece = input~charIn( , 1048576)
    if piece == '' then return sum
    sum = self~class~step(sum, piece)
  end


/* The algorithm that catalogues of checksums list as CRC-32/ISO-HDLC.        */
::class "CRC32" subclass Checksum

::method start class package unguarded
  return '00000000'

::method step class package unguarded
  use strict arg sum, string
  return crc32(sum, string)

::routine crc32 external "LIBRARY correxxt_packages ChecksumCrc32"


/* What a stem holds under the tails that its tail 0 counts.                  */
::routine stemItems
  use strict arg stem
  if \stem~hasIndex(0) then raise syntax 98.998 array (stem~string)
  wanted = stem[0]
  if \wanted~dataType('W') then raise syntax 26.904 array (stem~string, wanted)
  if wanted < 0 then raise syntax 26.904 array (stem~string, wanted)
  found = .Array~new
  do tail = 1 to wanted while stem~hasIndex(tail)
    found~append(stem[tail])
  end
  if tail <= wanted then raise syntax 40.924 array (tail)
  return found

::routine wrongClass
  use strict arg item, position
  raise syntax 93.989 array (position, -
    'data, such as a string, a stream or an ordered collection', item~string)
