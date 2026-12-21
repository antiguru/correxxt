sum = 0
do i = 1 to 4 while i > 0
  sum = sum + i
end
do i = 1 to 4
  stem.i = sum + i
end
do i = 1 to 4
  i = i + 1
end
do i = 1 to 4
  sum = length(sum)
end
do i = 1 to 999999999 by 2
  sum = sum + i
end
do label outer i = 1 to 2
  sum = sum + i
end outer
