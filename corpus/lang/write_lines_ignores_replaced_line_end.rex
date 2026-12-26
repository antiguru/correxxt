/* .File~writeLines ends each line with the system's line end, also after a
   program has replaced .endOfLine in the environment. */
file = 'write-lines-line-end.tmp'
saved = .endOfLine
.environment~endOfLine = 'EOL'
.File~writeLines(file, .array~of('a', 'b'), 'R')
.environment~endOfLine = saved
say c2x(charin(file, 1, 20)) == c2x('a' || .endOfLine || 'b' || .endOfLine)
call stream file, 'c', 'close'
call SysFileDelete file
