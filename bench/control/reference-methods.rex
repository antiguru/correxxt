/* Fixed-work, output-bearing control for reference-methods-spike.md.
   This is not a real application or a performance claim about other code. */
trace off
numeric digits 20
parse arg operation iterations width
if iterations = '' then iterations = 10000
if width = '' then width = 32
total = 0
select
  when operation == 'REVERSE' then do
    s = left(copies('ab c' || '09'x || 'd', width), width)
    do i = 1 to iterations
      result = s~reverse
      total = total + result~length
    end
    say total c2x(left(result, 1)) c2x(right(result, 1))
  end
  when operation == 'WORDS' then do
    s = left(copies('ab c' || '09'x || 'd', width), width)
    do i = 1 to iterations
      total = total + s~words
    end
    say total
  end
  when operation == 'ISEMPTY' then do
    empty = .array~new(width)
    other = .array~new(width)
    other[width] = .nil
    do i = 1 to iterations
      total = total + empty~isEmpty + other~isEmpty
    end
    say total
  end
  otherwise exit 2
end
