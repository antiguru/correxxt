/* One Routine object per internal package row, REXX and rexxutil alike:
   loadExternalRoutine, findRoutine, findPublicRoutine and imported-routine
   tables answer it, and a directive bound to the row has a copy of its own,
   whose ::ANNOTATE ROUTINE writes a table of its own. */
p = .context~package

-- a row's object outlives every reference a program holds to it
h = .Routine~loadExternalRoutine('x', 'LIBRARY rexxutil SysSleep')~identityHash
a = .array~new; do i = 1 to 50; a[i] = 'x' || i; end
r = .Routine~loadExternalRoutine('x', 'LIBRARY rexxutil SysSleep')
say 'kept' (r~identityHash == h) r~call(0)
drop r a

-- ~addRoutine files a row's object, whatever reached it and before any
-- package's routine table was asked for
p~addRoutine('S1', .Routine~loadExternalRoutine('x', 'LIBRARY rexxutil SysSleep'))
say 'add loaded' s1(0) (p~findRoutine('s1') == .Routine~loadExternalRoutine('x', 'LIBRARY rexxutil SysSleep'))
p~addPublicRoutine('S2', p~findRoutine('SysVersion'))
say 'add imported' s2()~word(1) (p~publicRoutines['S2'] == p~findRoutine('SysVersion'))
p~addRoutine('F1', .Routine~loadExternalRoutine('y', 'LIBRARY REXX Filespec'))
say 'add REXX' f1('n', '/a/b.c') (p~findRoutine('f1') == .Routine~loadExternalRoutine('y', 'LIBRARY REXX Filespec'))
z = .Package~new('z', "::routine zz external 'LIBRARY rexxutil SysSleep'")
p~addRoutine('S3', .Routine~loadExternalRoutine('w', 'LIBRARY rexxutil SysSleep'))
say 'before reflection' s3(0)
say 'reflection' (z~findRoutine('zz') == p~findRoutine('s3'))
p~addRoutine('S4', z~findRoutine('zz'))
say 'after reflection' s4(0) (p~findRoutine('s4') == p~findRoutine('s3'))

u = .Routine~loadExternalRoutine('x', 'LIBRARY rexxutil SysSleep')
f = .Routine~loadExternalRoutine('y', 'LIBRARY REXX Filespec')
say 'loadExternalRoutine twice' (.Routine~loadExternalRoutine('z', 'LIBRARY rexxutil syssleep') == u) -
  (.Routine~loadExternalRoutine('z', 'LIBRARY REXX FILESPEC') == f)
say 'directive' (p~findRoutine('rr') == u) (p~findRoutine('ff') == f) (p~findRoutine('gg') == f)
say 'routines table' (p~routines['RR'] == u) (p~routines['FF'] == f)
say 'imported' (p~importedRoutines['SYSSLEEP'] == u) (p~importedRoutines['FILESPEC'] == f)
say 'findRoutine' (p~findRoutine('SysSleep') == u) (p~findRoutine('Filespec') == f)
say 'findPublicRoutine' (p~findPublicRoutine('SysSleep') == u) (p~findPublicRoutine('Filespec') == f)
q = .Package~new('q', "::requires 'rexxutil' library")
say 'another package' (q~findRoutine('SysSleep') == u) (q~importedRoutines['SYSSLEEP'] == u)
say 'copy' (u~copy == u) u~copy~call(0)
say 'annotations' f~annotations~items f~annotation('k1') f~annotation('k2') u~annotation('k3')

p~addRoutine('FF2', p~findRoutine('ff'))
p~addRoutine('RR2', p~findRoutine('rr'))
say 'added' ff2('n', '/a/b.c') rr2(0) (p~findRoutine('rr2') == u)

::routine rr external 'LIBRARY rexxutil SysSleep'
::routine ff external 'LIBRARY REXX Filespec'
::routine gg external 'LIBRARY REXX Filespec'
::annotate routine ff k1 'one'
::annotate routine gg k2 'two'
::annotate routine rr k3 'three'
::requires 'rexxutil' library
::requires 'REXX' library
