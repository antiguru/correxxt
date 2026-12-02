/* u03: r[instr.throw.trace]. */
trace r
do
  throw user x description ("d" || "") additional ("a")
catch c = user x
  say c~description
end
trace i
do
  throw syntax 40.1 array ("F") description "z"
catch c = syntax
  say c~code
end
trace o
do
  interpret 'throw notready description "i"'
catch c = notready
  say "nr" c~description sigl
end
