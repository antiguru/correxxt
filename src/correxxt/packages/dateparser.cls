/*----------------------------------------------------------------------------*/
/* dateparser.cls: dates and times as strings of any format, and back.        */
/*                                                                            */
/* Written for this crate from the package's documented behaviour; its line   */
/* numbers are its own (Deviation 89).                                        */
/*----------------------------------------------------------------------------*/

/* Reads a string into a DateTime by a template.                              */
::class "DateParser" public

::method parse class unguarded
  use strict arg date, template, formats = (.DateFormats~defaultDateProperties)
  return .Reading~new(stringOf(date, 1), formatsOf(formats, 3)) -
    ~follow(stringOf(template, 2))

/* Writes a DateTime as a string by a template.                               */
::class "DateFormatter" public

::method format class unguarded
  use strict arg dateTime, template, -
    formats = (.DateFormats~defaultDateProperties)
  if \dateTime~isA(.DateTime) then
    raise syntax 88.914 array ('dateTime', .DateTime~id)
  return .Writing~new(dateTime, formatsOf(formats, 3)) -
    ~follow(stringOf(template, 2))

::routine stringOf
  use strict arg value, position
  string = value~request('String')
  if string == .nil then raise syntax 93.978 array (position, value)
  return string

::routine formatsOf
  use strict arg formats, position
  if \formats~isA(.DateFormats) then
    raise syntax 88.914 array ('formats', .DateFormats~id)
  return formats


/*----------------------------------------------------------------------------*/
/* Names, labels and separators.  All instances start out with the same       */
/* arrays, those of the constants.                                            */
/*----------------------------------------------------------------------------*/
::class "DateFormats" public

::constant normalDate "d MMM yyyy"
::constant isoDate "yyyy'-'MM'-'dd'T'HH':'mm':'ss.ffffff"
::constant utcIsoDate "yyyy'-'MM'-'dd'T'HH':'mm':'ss.ffffffzzzz"
::constant europeanDate "dd/MM/yy"
::constant longEuropeanDate "dd/MM/yyyy"
::constant orderedDate "yy/MM/dd"
::constant longOrderedDate "yyyy/MM/dd"
::constant standardDate "yyyy/MM/dd"
::constant usaDate "MM/dd/yy"
::constant longUsaDate "MM/dd/yyyy"
::constant civilTime "h:mmtt"
::constant normalTime "HH:mm:ss"
::constant longTime "HH:mm:ss.ffffff"
::constant ordinalDate "yyyy'-'ddd"
::constant weekNumberDate "yyyy'-W'ww'-'D"

::constant defaultDateSeparator "/"
::constant isoDateSeparator "-"
::constant defaultTimeSeparator ":"
::constant isoTimeSeparator ":"

::constant defaultDayNames (.Array~of('Monday', 'Tuesday', 'Wednesday', -
  'Thursday', 'Friday', 'Saturday', 'Sunday'))
::constant defaultDayAbbreviations (.Array~of('Mon', 'Tue', 'Wed', 'Thu', -
  'Fri', 'Sat', 'Sun'))
::constant defaultMonthNames (.Array~of('January', 'February', 'March', -
  'April', 'May', 'June', 'July', 'August', 'September', 'October', -
  'November', 'December'))
::constant defaultMonthAbbreviations (.Array~of('Jan', 'Feb', 'Mar', 'Apr', -
  'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'))
::constant defaultCivilLabels (.Array~of('am', 'pm'))
::constant defaultCivilShortLabels (.Array~of('a', 'p'))
::constant defaultOrdinalSuffixes (englishSuffixes())
::constant defaultDateProperties (self~new)

::attribute dayNames
::attribute dayAbbreviations
::attribute monthNames
::attribute monthAbbreviations
::attribute civilLabels
::attribute civilShortLabels
::attribute ordinalSuffixes
::attribute dateSeparator
::attribute timeSeparator

::method init
  expose dayNames dayAbbreviations monthNames monthAbbreviations civilLabels -
    civilShortLabels ordinalSuffixes dateSeparator timeSeparator
  use strict arg
  dayNames = self~defaultDayNames
  dayAbbreviations = self~defaultDayAbbreviations
  monthNames = self~defaultMonthNames
  monthAbbreviations = self~defaultMonthAbbreviations
  civilLabels = self~defaultCivilLabels
  civilShortLabels = self~defaultCivilShortLabels
  ordinalSuffixes = self~defaultOrdinalSuffixes
  dateSeparator = self~defaultDateSeparator
  timeSeparator = self~defaultTimeSeparator

::routine englishSuffixes
  suffixes = .Array~new
  do day = 1 to 31
    select
      when day % 10 = 1 then suffix = 'th'
      when day // 10 = 1 then suffix = 'st'
      when day // 10 = 2 then suffix = 'nd'
      when day // 10 = 3 then suffix = 'rd'
      otherwise suffix = 'th'
    end
    suffixes~append(suffix)
  end
  return suffixes


/*----------------------------------------------------------------------------*/
/* Goes through a template from the left and sends the subclass a message for */
/* each of its parts, so a fault in the string comes before one that is       */
/* further to the right in the template.                                      */
/*----------------------------------------------------------------------------*/
::class "Template"

/* The longest run of each pattern character.                                 */
::constant longest (.StringTable~of(('d', 5), ('D', 3), ('f', 6), ('h', 2), -
  ('H', 2), ('m', 2), ('M', 4), ('s', 2), ('t', 2), ('w', 2), ('y', 4), -
  ('z', 4)))

::method walk
  use strict arg template
  at = 1
  do while at <= template~length
    letter = template[at]
    if letter == '"' | letter == "'" then do
      from = at + 1
      do forever
        end = template~pos(letter, from)
        if end = 0 then call badTemplate template
        if \template~match(end + 1, letter) then leave
        from = end + 2
      end
      self~literal(template~substr(at + 1, end - at - 1) -
        ~changeStr(letter || letter, letter))
      at = end + 1
    end
    else if letter == '/' | letter == '-' then do
      self~dateSeparator(letter)
      at += 1
    end
    else if letter == ':' then do
      self~timeSeparator
      at += 1
    end
    else if self~longest~hasIndex(letter) then do
      end = template~verify(letter, , at)
      if end = 0 then end = template~length + 1
      if end - at > self~longest[letter] then call badTemplate template
      self~part(letter, end - at)
      at = end
    end
    else do
      self~literal(letter)
      at += 1
    end
  end

::routine badTemplate
  use strict arg template
  raise syntax 88.932 array (template)


/*----------------------------------------------------------------------------*/
/* Writing.                                                                   */
/*----------------------------------------------------------------------------*/
::class "Writing" subclass "Template"

::method init
  expose dateTime formats text
  use strict arg dateTime, formats
  text = .MutableBuffer~new

::method follow
  expose text
  use strict arg template
  self~walk(template)
  return text~string

::method literal
  expose text
  use strict arg characters
  text~append(characters)

::method dateSeparator
  expose formats text
  use strict arg character
  text~append(formats~dateSeparator)

::method timeSeparator
  expose formats text
  use strict arg
  text~append(formats~timeSeparator)

::method part
  expose dateTime formats text
  use strict arg letter, length
  select case letter
    when 'd' then
      select case length
        when 1 then text~append(dateTime~day)
        when 2 then text~append(dateTime~day~right(2, 0))
        when 3 then text~append(dateTime~yearDay)
        when 4 then text~append(dateTime~yearDay~right(3, 0))
        when 5 then text~append(dateTime~day, -
          formats~ordinalSuffixes[dateTime~day])
      end
    when 'D' then
      select case length
        when 1 then text~append(dateTime~weekDay)
        when 2 then text~append(formats~dayAbbreviations[dateTime~weekDay])
        when 3 then text~append(formats~dayNames[dateTime~weekDay])
      end
    when 'M' then
      select case length
        when 1 then text~append(dateTime~month)
        when 2 then text~append(dateTime~month~right(2, 0))
        when 3 then text~append(formats~monthAbbreviations[dateTime~month])
        when 4 then text~append(formats~monthNames[dateTime~month])
      end
    when 'y' then
      select case length
        when 1 then text~append(dateTime~year // 100)
        when 2 then text~append((dateTime~year // 100)~right(2, 0))
        when 3 then text~append(dateTime~year + 0)
        when 4 then text~append(dateTime~year)
      end
    when 'h' then
      if length = 1 then text~append(civilHour(dateTime~hours))
      else text~append(dateTime~hours)
    when 'H' then
      if length = 1 then text~append(civilHour(dateTime~hours)~right(2, 0))
      else text~append(dateTime~hours~right(2, 0))
    when 'm' then text~append(dateTime~minutes~right( -
      max(length, dateTime~minutes~length), 0))
    when 's' then text~append(dateTime~seconds~right( -
      max(length, dateTime~seconds~length), 0))
    when 'f' then
      text~append(dateTime~microseconds~right(6, 0)~left(length))
    when 't' then do
      number = dateTime~hours % 12 + 1
      if length = 1 then text~append(formats~civilShortLabels[number])
      else text~append(formats~civilLabels[number])
    end
    when 'w' then text~append(dateTime~weekNumber~right( -
      max(length, dateTime~weekNumber~length), 0))
    when 'z' then text~append(self~offset(length))
  end

::method offset private
  expose dateTime formats
  use strict arg length
  minutes = dateTime~offset~totalMinutes
  if minutes = 0 then return 'Z'
  sign = '+'
  if minutes < 0 then sign = '-'
  minutes = minutes~abs
  hours = minutes % 60
  if length > 1 then hours = hours~right(2, 0)
  if length < 3 then return sign || hours
  minutes = (minutes // 60)~right(2, 0)
  if length = 3 then return sign || hours || minutes
  return sign || hours || formats~timeSeparator || minutes

::routine civilHour
  use strict arg hour
  hour = hour // 12
  if hour = 0 then return 12
  return hour


/*----------------------------------------------------------------------------*/
/* Reading.  PARTS has the value of each part that the string gives, and AT   */
/* is the position of the next character.                                     */
/*----------------------------------------------------------------------------*/
::class "Reading" subclass "Template"

::method init
  expose text formats parts at
  use strict arg text, formats
  parts = .StringTable~new
  at = 1

::method follow
  expose text parts at template
  use strict arg template
  self~walk(template)
  if at <= text~length then self~fail
  return self~dateTime

::method fail private
  expose text template
  use strict arg
  raise syntax 88.933 array (text, template)

/* A part that is there more than once has the same value each time.          */
::method put private
  expose parts
  use strict arg name, value
  if parts~hasIndex(name), parts[name] \== value then self~fail
  parts[name] = value

::method literal
  use strict arg characters
  if \self~passes(characters) then self~fail

/* Whether the string goes on with CHARACTERS.  If so, they are passed over.  */
::method passes private
  expose text at
  use strict arg characters
  if \text~match(at, characters) then return characters == ''
  at += characters~length
  return .true

::method dateSeparator
  expose formats
  use strict arg character
  if self~passes(formats~dateSeparator) then return
  if \self~passes(character) then self~fail

::method timeSeparator
  expose formats
  use strict arg
  if \self~passes(formats~timeSeparator) then self~fail

/* A number of at least LEAST and at most MOST digits, as many as there are,  */
/* from LOW to HIGH.                                                          */
::method number private
  expose text at
  use strict arg least, most, low, high
  end = text~verify('0123456789', , at)
  if at > text~length then end = at
  else if end = 0 then end = text~length + 1
  digits = min(end - at, most)
  if digits < least then self~fail
  number = text~substr(at, digits) + 0
  if number < low | number > high then self~fail
  at += digits
  return number

/* The number of the first of NAMES that the string goes on with, in any      */
/* case.                                                                      */
::method name private
  expose text at
  use strict arg names
  do number = 1 to names~last
    name = names[number]
    if \text~caselessMatch(at, name) then iterate
    at += name~length
    return number
  end
  self~fail

::method part
  expose formats
  use strict arg letter, length
  select case letter
    when 'd' then
      select case length
        when 1 then self~put('day', self~number(1, 2, 1, 31))
        when 2 then self~put('day', self~number(2, 2, 1, 31))
        when 3 then self~put('yearDay', self~number(1, 3, 1, 366))
        when 4 then self~put('yearDay', self~number(3, 3, 1, 366))
        when 5 then do
          day = self~number(1, 2, 1, 31)
          self~put('day', day)
          self~literal(formats~ordinalSuffixes[day])
        end
      end
    when 'D' then
      select case length
        when 1 then self~put('weekDay', self~number(1, 1, 1, 7))
        when 2 then self~put('weekDay', self~name(formats~dayAbbreviations))
        when 3 then self~put('weekDay', self~name(formats~dayNames))
      end
    when 'M' then
      select case length
        when 1 then self~put('month', self~number(1, 2, 1, 12))
        when 2 then self~put('month', self~number(2, 2, 1, 12))
        when 3 then self~put('month', self~name(formats~monthAbbreviations))
        when 4 then self~put('month', self~name(formats~monthNames))
      end
    when 'y' then
      select case length
        when 1 then self~put('year', nearYear(self~number(1, 2, 0, 99)))
        when 2 then self~put('year', nearYear(self~number(2, 2, 0, 99)))
        when 3 then self~put('year', self~number(1, 4, 1, 9999))
        when 4 then self~put('year', self~number(4, 4, 1, 9999))
      end
    /* An hour of the 12-hour clock counts from 0, so 12 is 0.                */
    when 'h', 'H' then do
      least = 1 + (letter == 'H')
      if length = 1 then self~put('hour', self~number(least, 2, 1, 12) // 12)
      else self~put('hour', self~number(least, 2, 0, 23))
      self~applyLabel
    end
    when 'm' then self~put('minute', self~number(length, 2, 0, 59))
    when 's' then self~put('second', self~number(length, 2, 0, 59))
    when 'f' then self~put('microsecond', -
      self~number(length, length, 0, 999999) * 10 ** (6 - length))
    when 't' then do
      if length = 1 then self~put('label', self~name(formats~civilShortLabels))
      else self~put('label', self~name(formats~civilLabels))
      self~applyLabel
    end
    when 'w' then self~put('week', self~number(length, 2, 1, 53))
    when 'z' then self~offset(length)
  end

/* An hour is that of the 24-hour clock once the label is known.              */
::method applyLabel private
  expose parts
  use strict arg
  if \parts~hasIndex('hour') then return
  if parts['label'] = 1, parts['hour'] >= 12 then self~fail
  if parts['label'] = 2, parts['hour'] < 12 then parts['hour'] += 12

/* An offset, in minutes.  Only one of zero can be there more than once.      */
::method offset private
  expose formats parts
  use strict arg length
  if self~passes('Z') then do
    self~put('offset', 0)
    return
  end
  sign = 1
  if self~passes('-') then sign = -1
  else self~passes('+')
  minutes = self~number(min(length, 2), 2, 0, 15) * 60
  if length = 4 then do
    if formats~timeSeparator == '' then self~fail
    self~timeSeparator
  end
  if length > 2 then minutes += self~number(2, 2, 0, 59)
  if minutes > 900 then self~fail
  if minutes > 0, parts~hasIndex('offset') then self~fail
  self~put('offset', sign * minutes)

/* The year with the last two digits YEAR that is at most 50 years before     */
/* this year, or at most 49 after it.                                         */
::routine nearYear
  use strict arg year
  first = .DateTime~new~year - 50
  return first + (year - first) // 100 + 100 * ((year - first) // 100 < 0)

/* What the parts stand for.                                                  */
::method dateTime private
  expose parts
  use strict arg
  if parts~hasIndex('label'), \parts~hasIndex('hour') then self~fail
  date = self~date
  arguments = .Array~of(date~year, date~month, date~day)
  do name over 'hour', 'minute', 'second', 'microsecond'
    value = parts~at(name)
    if value == .nil then value = 0
    arguments~append(value)
  end
  if parts~hasIndex('offset') then arguments~append(parts['offset'])
  return .DateTime~sendWith('new', arguments)

::method date private
  expose parts
  use strict arg
  year = parts~at('year')
  dated = .false
  do name over 'year', 'month', 'day', 'yearDay', 'week'
    if parts~hasIndex(name) then dated = .true
  end
  if year == .nil then year = .DateTime~new~year
  if parts~hasIndex('month') \== parts~hasIndex('day') then self~fail
  select
    when \dated then date = .DateTime~new(1, 1, 1)
    when parts~hasIndex('month') then
      date = .DateTime~new(year, parts['month'], parts['day'])
    when parts~hasIndex('yearDay') then do
      date = .DateTime~new(year, 1, 1)
      if parts['yearDay'] > date~daysInYear then self~fail
      date = date~addDays(parts['yearDay'] - 1)
    end
    when parts~hasIndex('week'), parts~hasIndex('year') then do
      /* January 4 is always in week 1, and the Thursday of a week in the     */
      /* year that the week belongs to.                                       */
      date = .DateTime~new(year, 1, 4)
      day = parts~at('weekDay')
      if day == .nil then day = 1
      thursday = 7 * (parts['week'] - 1) + 4 - date~weekDay
      if year = 9999, date~yearDay + thursday + max(day - 4, 0) > 365 then
        raise syntax 88.907 array ('week', 1, 52, parts['week'])
      date = date~addDays(thursday + day - 4)
    end
    otherwise self~fail
  end
  /* This also refuses a week that the year doesn't have.                     */
  if parts~hasIndex('yearDay'), parts['yearDay'] \= date~yearDay then
    self~fail
  if parts~hasIndex('week'), parts['week'] \= date~weekNumber then self~fail
  if parts~hasIndex('weekDay'), parts['weekDay'] \= date~weekDay then self~fail
  return date
