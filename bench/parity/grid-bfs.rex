/* Original grid-search control inspired by puzzle workloads. An open left
   column and bottom row always provide a path; interior walls are generated
   deterministically. No puzzle text or input is used. */
width = 193
height = 151
stride = width + 2
size = stride * (height + 2)
open = .array~new(size)
do y = 1 to height
  do x = 1 to width
    if x = 1 | y = height | (x * 17 + y * 29) // 31 < 22 then
      open[y * stride + x + 1] = 1
  end
end

first = stride + 2
last = height * stride + width + 1
offsets = .array~of(1, -1, stride, -stride)
total = 0
checksum = 0
do 12
  distance = .array~new(size)
  distance[first] = 0
  pending = .queue~new
  pending~queue(first)
  do while pending~items > 0
    at = pending~pull
    steps = distance[at]
    total = total + 1
    checksum = checksum + steps
    do offset over offsets
      next = at + offset
      if open[next] \== .nil & distance[next] == .nil then do
        distance[next] = steps + 1
        pending~queue(next)
      end
    end
  end
end
say distance[last] total checksum
