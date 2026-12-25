/* A deliberately adverse receiver. A reference expressed as ordinary
   virtual sends is not a specification of what today's primitive does.
   Explicit class scope is a possible next step, not a complete solution. */
trace off
s = .OddString~new('abc')
say 'String:' '['s~reverse']' '['s~naiveReverse']' '['s~scopedReverse']'
say 'Words:' s~words s~naiveWords s~scopedWords
a = .OddArray~new(8)
say 'Empty array:' a~isEmpty a~naiveEmpty a~scopedEmpty
a[8] = .nil
say 'Occupied array:' a~isEmpty a~naiveEmpty a~scopedEmpty
return
::class OddString subclass String
::method length
  return 0
::method substr
  return '!'
::method naiveReverse
  answer = ''
  do i = self~length to 1 by -1
    answer = answer || self~substr(i, 1)
  end
  return answer
::method scopedReverse
  answer = ''
  do i = self~length:.String to 1 by -1
    answer = answer || self~substr:.String(i, 1)
  end
  return answer
::method naiveWords
  count = 0
  inWord = .false
  do i = 1 to self~length
    byte = self~substr(i, 1)
    if byte == ' ' | byte == '09'x then inWord = .false
    else if \inWord then do
      count += 1
      inWord = .true
    end
  end
  return count
::method scopedWords
  count = 0
  inWord = .false
  do i = 1 to self~length:.String
    byte = self~substr:.String(i, 1)
    if byte == ' ' | byte == '09'x then inWord = .false
    else if \inWord then do
      count += 1
      inWord = .true
    end
  end
  return count
::class OddArray subclass Array
::method items
  return 42
::method naiveEmpty
  return self~items == 0
::method scopedEmpty
  return self~items:.Array == 0
