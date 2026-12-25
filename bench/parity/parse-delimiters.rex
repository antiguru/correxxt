/* Four texts that a variable delimiter splits at different places.
   All eight proper fields cross the inline-handle boundary on x86-64.
   Print their exact bytes (including each left field's trailing space). */
p0 = 'k'
do 200000
  rc = 'Soup in my largest kettle bubbles'; parse var rc p1 (p0) p5
  rc = 'in my largest kettle bubbles Soup'; parse var rc p2 (p0) p6
  rc = 'my largest kettle bubbles Soup in'; parse var rc p3 (p0) p7
  rc = 'largest kettle bubbles Soup in my'; parse var rc p4 (p0) p8
end
say '['p1']['p5']'
say '['p2']['p6']'
say '['p3']['p7']'
say '['p4']['p8']'
