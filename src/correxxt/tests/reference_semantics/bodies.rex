/* Executable reference semantics, used only by tests. Each routine's
   domain and primitive dependencies are recorded beside the spec links
   in docs/design/reference-semantics.md. No call to its own target. */

::routine referenceReverse
  use strict arg s
  numeric digits 20
  answer = ''
  do i = s~length to 1 by -1
    answer = answer || s~substr(i, 1)
  end
  return answer

::routine referenceWords
  use strict arg s
  numeric digits 20
  count = 0
  inWord = .false
  do i = 1 to s~length
    byte = s~substr(i, 1)
    if byte == ' ' | byte == '09'x then inWord = .false
    else if \inWord then do
      count = count + 1
      inWord = .true
    end
  end
  return count

/* The slot rule rather than the cached item count. A stored .nil is an item.
   Domain: exact, one-dimensional Arrays. */
::routine referenceArrayIsEmpty
  use strict arg a
  numeric digits 20
  do i = 1 to a~size
    if a~hasIndex(i) then return .false
  end
  return .true
