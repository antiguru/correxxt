/* A RAISE PROPAGATE RETURN in an internal routine of a method made with
 * .method~new is raised again in that method, at or below the trapping
 * level: the report names the method, as the method's own levels do, and
 * the line of the clause it is raised again in. */
m = .method~new('run', .array~of('signal on syntax name s', 'call inner', 'exit', -
  'inner: say 1 + "a"', 's: call p', "say 'p back'", 'exit', 'p: raise propagate return'))
o = .w~new
o~sm(m)
o~run
::class w
::method sm
  self~setMethod('RUN', arg(1))
