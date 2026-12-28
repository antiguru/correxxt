/* The name of a program called by a symbol, whose value is in capitals, when
   its file's name has capitals in the middle. A system whose names are
   spelled in one case only finds no such program; on one that finds a name
   in any case the name is that of the file. */
call lineout 'CallSpellingQz.rex', 'parse source . . name; return name'
call lineout 'CallSpellingQz.rex'
signal on syntax name notFound
call callspellingqz
name = translate(result, '/', '\')
say 'called' substr(name, lastpos('/', name) + 1)
signal done
notFound:
say 'not found' condition('o')~code
done:
call SysFileDelete 'CallSpellingQz.rex'
