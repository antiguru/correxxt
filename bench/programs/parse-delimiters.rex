/* The four variable-delimiter shapes of fixed-work REXXCPS.
   All eight proper fields cross the inline-handle boundary on x86-64.
   Print their exact bytes (including each left field's trailing space). */
p0 = 'b'
do 200000
  rc = 'This is an awfully boring program'; parse var rc p1 (p0) p5
  rc = 'is an awfully boring program This'; parse var rc p2 (p0) p6
  rc = 'an awfully boring program This is'; parse var rc p3 (p0) p7
  rc = 'awfully boring program This is an'; parse var rc p4 (p0) p8
end
say '['p1']['p5']'
say '['p2']['p6']'
say '['p3']['p7']'
say '['p4']['p8']'
