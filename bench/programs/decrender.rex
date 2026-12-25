/* decimal control plus the renderings rexxcps performs on the control value */
total=0
n = 400000
do i=1 to n
  do j=1.3 to 2.6 by 1.3
    if length(j)+4>25 then say 'no'
    if j='teapot'     then say 'no'
    total=total+1
    end
  end
say total
