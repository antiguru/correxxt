/* Experimental executable reference bodies for native methods.
   This file is not installed in the normal library. It deliberately does
   not call the operation it specifies, or its corresponding BIF. */

return

/* r[bif.reverse.result], r[bif.reverse.bytes]. */
::method stringReverse unguarded
  use strict arg
  numeric digits 20
  n = self~length
  if n <= 1 then return self
  answer = ''
  do i = n to 1 by -1
    answer = answer || self~substr(i, 1)
  end
  return answer

/* Words begin at a non-separator following a separator or the start.
   Only space and horizontal tab separate words. */
::method stringWords unguarded
  use strict arg
  numeric digits 20
  count = 0
  inWord = .false
  do i = 1 to self~length
    byte = self~substr(i, 1)
    if byte == ' ' | byte == '09'x then inWord = .false
    else if \inWord then do
      count = count + 1
      inWord = .true
    end
  end
  return count

/* An Array can have slots without items; size is not its cardinality.
   The dispatcher admits only exact Array receivers for this experiment. */
::method arrayIsEmpty unguarded
  use strict arg
  return self~items == 0
