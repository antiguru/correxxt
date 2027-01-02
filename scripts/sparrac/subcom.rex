address gnuplot
'set terminal png'
'set output "smoke.png"'
'plot x*x'
'unset output'
say address()
-- The upstream handler does not initialize the classic return buffer. Do not inspect RC.
::requires 'rxgnuplot' library
