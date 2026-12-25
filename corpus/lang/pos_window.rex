/* POS's fourth argument: the whole needle has to fit in the window.

   ooRexx once found a match one position past the window as well, where an
   earlier position in the window held the needle's first byte and not the
   whole needle (SF #2083, fixed in r13268, and entry 3 of
   oracle-crashes.txt). Such a position is a decoy below. The cases are the
   ones where the old answer differed, each paired with the case one step
   away.

   An engine that lets a match BEGIN anywhere in the window answers 9 for A2
   and A3, 3 for B1 and B2, 5 for C1 and 4 for D1 and D2. The old answers
   were 9 for A2, 3 for B2, 5 for C1 and 4 for D1, and 0 for A3, B1 and D2.

   A needle whose last byte is '00'x is not here. It has to fit in the window
   too, so POS does not find it at the end of a haystack that lacks the
   '00'x, and CHANGESTR leaves such a haystack as it is. The old CHANGESTR
   copied past the end of the string and crashed there, which is what the
   entry named above
   records. */

zh = 'banana bandana abracadabra'

/* A: the window widened one step at a time over a fixed start. A2 ends on
   the first byte of the match; A1 is the same window one narrower. A3 and A4
   hold the same match under a start that sits on it, and A4 is the one that
   holds all of it. */
say 'A1' pos('an', zh, 6, 3)
say 'A2' pos('an', zh, 6, 4)
say 'A3' pos('an', zh, 9, 1)
say 'A4' pos('an', zh, 9, 2)

/* B: the two haystacks differ only in the decoy 'a' at B2's first byte, which
   is not a match and cannot be one. It must not make the position past the
   window reachable. */
say 'B1' pos('an', 'zxan', 1, 3)
say 'B2' pos('an', 'axan', 1, 3)

/* C: two decoys, with the match one position past the window in C1 and two
   positions past it in C2. Neither is
   found. */
say 'C1' pos('an', 'axaxan', 1, 5)
say 'C2' pos('an', 'axaxan', 1, 4)

/* D: the same for a three-byte needle, with a decoy in D1 and with none in
   D2. */
say 'D1' pos('abc', 'axxabc', 1, 5)
say 'D2' pos('abc', 'zxxabc', 1, 5)

/* E: a one-byte needle, which can have no decoy, as its first byte is all of
   it. E1 ends before the match, and E2 is its
   adjacent success. */
say 'E1' pos('a', 'zza', 1, 2)
say 'E2' pos('a', 'zza', 1, 3)

/* F: the plain forms, so a change that broke ordinary POS while keeping the
   blocks above would still be caught here. */
say 'F1' pos('an', zh)
say 'F2' pos('an', zh, 3)
say 'F3' pos('zz', zh)
say 'F4' pos('an', 'banana', 1, 2)
