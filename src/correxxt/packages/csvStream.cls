/*----------------------------------------------------------------------------*/
/* csvStream.cls: a stream that reads and writes rows of CSV fields.          */
/*                                                                            */
/* Written for this crate from the package's documented behaviour; its line   */
/* numbers are its own (Deviation 89).                                        */
/*----------------------------------------------------------------------------*/

/* A row can take several lines, as a quoted field can hold line ends.  With  */
/* headers, the first row names the columns: OPEN reads it, and CLOSE writes  */
/* it when its text is no longer the one in the file.                         */
::class csvStream subclass Stream public

::attribute delimiter
::attribute qualifier
::attribute stripChar
::attribute skipHeaders
::attribute headers
::attribute values
::attribute rawText
/* What stands between the lines of a field that has more than one.           */
::attribute lineEnd
/* .true leaves out a UTF-8 byte order mark at the start of the file.         */
::attribute skipBOM?
/* What was wrong with the last row that is no CSV, or .nil.                  */
::attribute lastDataError

::attribute stripOption get
::attribute stripOption set
  expose stripOption
  use strict arg option
  letter = option~strip~left(1)~upper
  if 'BLTN'~pos(letter) = 0 then
    raise syntax 40.904 array ('STRIPOPTION', 1, 'BLTN', option)
  stripOption = option

/* A second argument that is true or an abbreviation of HEADERS says that the */
/* first row has the names of the columns.                                    */
::method init
  expose delimiter qualifier stripOption stripChar skipHeaders values rawText -
    lineEnd skipBOM? lastDataError hasHeaders isOpen startsLine headerEnd -
    mark begun faulty
  use arg name = "", headersExist = .false
  delimiter = ','
  qualifier = '"'
  stripOption = 'N'
  stripChar = ' '
  skipHeaders = .true
  values = .nil
  rawText = ''
  lineEnd = .endOfLine
  skipBOM? = .false
  lastDataError = .nil
  faulty = .false
  isOpen = .false
  startsLine = .false
  headerEnd = 0
  mark = ''
  begun = .false
  hasHeaders = headersExist = .true | 'HEADERS'~abbrev(headersExist~upper)
  self~init:super(name)

/* HEADEREND is the number of characters that the header takes in the file    */
/* with the byte order mark before it, MARK is that mark where it was left    */
/* out, and MAYWRITE says whether CLOSE may change the header.                */
::method open
  expose headers hasHeaders skipHeaders isOpen mayWrite headerEnd startsLine -
    mark begun
  options = arg(1, 'a')
  self~open:super(options~allItems~toString('L', ' '))
  isOpen = .true
  startsLine = .false
  mark = ''
  begun = .false
  if \hasHeaders then return
  headers = .csvStreamHeader~new
  headerEnd = 0
  words = options~allItems~toString('L', ' ')~upper
  mayWrite = words~wordPos('READ') = 0
  if self~state:super \== 'READY' then return
  reader = self
  onlyWrites = words~wordPos('WRITE') > 0
  if onlyWrites then do
    reader = .Stream~new(self~qualify)
    reader~open('read')
  end
  if reader~chars > 0 then do
    do name over self~readRow(reader)
      headers~append(name)
    end
    headerEnd = reader~query('seek read') - 1
    if \onlyWrites, \skipHeaders then self~seek('=1 read')
  end
  if onlyWrites then reader~close

::method close
  expose headers hasHeaders isOpen mayWrite headerEnd mark
  self~close:super
  if \isOpen then return
  isOpen = .false
  if \hasHeaders then return
  if \mayWrite then return
  if headers~last = 0 then return
  fields = .Array~new
  do number = 1 to headers~last
    fields~append(self~quoted(headers~field(number)~name~string))
  end
  header = mark || fields~toString('L', self~delimiter)
  file = .Stream~new(self~qualify)
  file~open('read')
  old = ''
  if headerEnd > 0 then old = file~charIn(1, headerEnd)
  if old~strip('T', '0a'x)~strip('T', '0d'x) == header then do
    file~close
    return
  end
  rest = ''
  if file~chars > 0 then rest = file~charIn(headerEnd + 1, file~chars)
  file~close
  file~open('write replace')
  file~lineOut(header)
  file~charOut(rest)
  file~close

/* The header reaches the file also when the program leaves out the CLOSE.    */
::method uninit
  expose isOpen
  if isOpen == .true then self~close

::method state
  expose faulty
  if faulty then return 'ERROR'
  return self~state:super

::method description
  expose faulty lastDataError
  if faulty then return 'ERROR:'lastDataError
  return self~description:super

/* Both hold the same fields as the stream's own list, but a list of its own. */
::method getHeaders
  expose headers
  return headers~copy

::method setHeaders
  expose headers
  use arg newHeaders
  if \newHeaders~isA(.csvStreamHeader) then
    raise syntax 93.948 array (1, .csvStreamHeader~id)
  headers = newHeaders~copy

::method csvLineIn
  expose headers hasHeaders values isOpen
  if hasHeaders, \isOpen then self~open
  row = self~readRow(self)
  if hasHeaders then do
    values = .Table~new
    do number = 1 to headers~last
      value = row[number]
      if value == .nil then value = ''
      values[headers~field(number)~name] = value
    end
  end
  return row

/* Reads the fields of the next row from READER.  A field that isn't CSV is   */
/* kept as it stands, and makes the stream's state ERROR.                     */
::method readRow private
  expose delimiter qualifier rawText lineEnd skipBOM? lastDataError faulty -
    headers mark begun
  use strict arg reader
  atStart = .false
  if skipBOM? = .true then do
    /* A pipe has no position, nor has a stream before it is opened.          */
    atStart = \begun
    if reader~query('streamType') == 'PERSISTENT' then
      atStart = reader~query('seek read') = 1
  end
  begun = .true
  text = reader~lineIn
  if atStart, text~startsWith('efbbbf'x) then do
    mark = 'efbbbf'x
    text = text~substr(4)
  end
  row = .Array~new
  if text~pos(qualifier) = 0 then do
    /* The commonest row has no qualifier at all.                             */
    if text~pos(delimiter) = 0 then text = text || delimiter
    rawText = text
    do field over text~makeArray(delimiter)
      row~append(self~stripped(field))
    end
    if row~last == .nil then row~append('')
    return row
  end
  start = 1
  number = 0
  do label fields until start > text~length
    number += 1
    fieldFault = .nil
    literal = .false
    if text~match(start, qualifier) then do
      literal = .true
      from = start + qualifier~length
      end = 0
      do label closing forever
        end = text~pos(qualifier, from)
        if end = 0 then do
          if reader~chars = 0 then leave closing
          from = text~length + 1
          if text~isA(.String) then text = .MutableBuffer~new(text)
          text~append('' || lineEnd, reader~lineIn)
          iterate closing
        end
        from = end + qualifier~length
        if \text~match(from, qualifier) then leave closing
        from += qualifier~length
      end
      if end = 0 then do
        field = text~substr(start + qualifier~length)
        next = text~length + 1
        fieldFault = 'has no closing qualifier'
      end
      else do
        next = from
        field = text~substr(start + qualifier~length, -
          end - start - qualifier~length)
        if next <= text~length, \text~match(next, delimiter) then do
          next = self~unquotedEnd(text, next)
          field = text~substr(start, next - start)
          if field~countStr(qualifier) // 2 = 1 then
            fieldFault = 'has no closing qualifier'
          if field~endsWith(qualifier) then
            field = field~substr(1 + qualifier~length, -
              field~length - 2 * qualifier~length)
        end
      end
    end
    else do
      next = self~unquotedEnd(text, start)
      field = text~substr(start, next - start)
      if field~pos(qualifier) > 0 then
        fieldFault = 'has a qualifier that is not its first character'
    end
    if qualifier \== '' then
      field = field~changeStr(qualifier || qualifier, qualifier)
    row~append(self~stripped(field))
    if fieldFault \== .nil then do
      faulty = .true
      lastDataError = 'Field' number 'of the CSV row' fieldFault '('qualifier')'
    end
    if literal, reader == self, headers~isA(.csvStreamHeader), -
      number <= headers~last then headers~field(number)~literal = .true
    start = next + delimiter~length
  end fields
  rawText = text~string
  return row

::method stripped private
  expose stripOption stripChar
  use strict arg field
  option = stripOption~strip~left(1)~upper
  if option == 'N' then return field
  return field~strip(option, stripChar)

/* The position of the delimiter that ends the field that starts at START, or */
/* the one after the text.  A delimiter between two qualifiers does not count */
/* where the text has the second one.                                         */
::method unquotedEnd private
  expose delimiter qualifier
  use strict arg text, start
  first = text~pos(delimiter, start)
  if first = 0 then return text~length + 1
  end = first
  from = start
  do forever
    opening = text~pos(qualifier, from, end - from + qualifier~length)
    if opening = 0 | opening > end then return end
    closing = text~pos(qualifier, opening + qualifier~length)
    if closing = 0 then return first
    from = closing + qualifier~length
    end = text~pos(delimiter, from)
    if end = 0 then return text~length + 1
  end

::method csvLineOut
  expose headers hasHeaders isOpen delimiter qualifier
  if \arg(1, 'e') then do
    self~close
    return
  end
  row = arg(1)
  if \isOpen, hasHeaders | self~state:super == 'UNKNOWN' then self~open
  if hasHeaders, self~namesFields(row) then row = self~arrange(row)
  else if \row~isA(.Array) then do
    if \row~hasMethod('makeArray') then raise syntax 93.953 array (1)
    row = row~makeArray
  end
  fields = .Array~new
  do number = 1 to row~last + 0
    value = row[number]
    column = .nil
    if hasHeaders then column = headers~field(number)
    if value == .nil then fields~append('')
    else fields~append(self~written(value, column))
  end
  self~endLastLine
  return self~lineOut(fields~toString('L', delimiter))

/* Only these classes themselves say which column a value belongs to.  Any    */
/* other collection, one of a subclass too, is written as its Array.          */
::method namesFields private
  use strict arg row
  return .Array~of(.Table, .Directory, .Stem)~hasItem(row~class)

/* The values of a collection, each at the number of its column.  A name that */
/* is not among the headers gets a new column.                                */
::method arrange private
  expose headers
  use strict arg row
  numbers = .Table~new
  do number = 1 to headers~last
    numbers[headers~field(number)~name] = number
  end
  arranged = .Array~new
  do with index name item value over row
    if row~isA(.Stem), name == 0 then iterate
    if \numbers~hasIndex(name) then do
      headers~append(name)
      numbers[name] = headers~last
    end
    arranged[numbers[name]] = value
  end
  return arranged

::method written private
  use strict arg value, column
  literal = .false
  if column \== .nil then literal = column~literal == .true
  if \literal then do
    if value~dataType('N') then return value~strip('B', '09'x' ')
    if value == '' then return ''
    if column \== .nil then column~literal = .true
  end
  return self~quoted(value)

/* A value that is a quoted field already stays as it is.                     */
::method quoted private
  expose qualifier
  use strict arg value
  if qualifier == '' then return value
  if value~length >= 2 * qualifier~length, value~startsWith(qualifier), -
    value~endsWith(qualifier) then do
    inner = value~substr(1 + qualifier~length, -
      value~length - 2 * qualifier~length)
    if inner~changeStr(qualifier || qualifier, '')~pos(qualifier) = 0 then
      return value
  end
  return qualifier || value~changeStr(qualifier, qualifier || qualifier) || -
    qualifier

/* A row starts on a line of its own, also after a file whose last line has   */
/* no line end.  Only the first row that is written after OPEN has to look.   */
::method endLastLine private
  expose startsLine headerEnd
  use strict arg
  if startsLine then return
  startsLine = .true
  if self~query('streamType') \== 'PERSISTENT' then return
  file = .Stream~new(self~qualify)
  file~open('read')
  size = file~chars
  if size > 0, self~query('seek write') = size + 1, -
    file~charIn(size, 1) \== '0a'x then do
    self~charOut(.endOfLine)
    if headerEnd = size then headerEnd += .endOfLine~length
  end
  file~close

/* The columns of a stream with headers.                                      */
::class csvStreamHeader

::method init
  expose fields
  use strict arg
  fields = .Array~new

::method last
  expose fields
  use strict arg
  last = fields~last
  if last == .nil then return 0
  return last

::method append package
  use strict arg name
  self~field(self~last + 1)~name = name

/* A column that is not there yet comes into being, with those before it.     */
::method field
  expose fields
  use arg number
  if \arg(1, 'e') then raise syntax 93.907 array (1, '')
  if \number~dataType('W') | number < 1 then
    raise syntax 93.907 array (1, number)
  do next = self~last + 1 to number
    fields[next] = .csvStreamField~new('Field' next)
  end
  return fields[number]

/* LITERAL is true once a value of the column was written in qualifiers.      */
::class csvStreamField

::attribute name
::attribute literal

::method init
  expose name
  use strict arg name
