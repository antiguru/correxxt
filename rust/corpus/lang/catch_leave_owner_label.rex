/* m18: r[instr.catch.inside]. */
do label blk
 x = 1/0
catch syntax
 leave blk
end
