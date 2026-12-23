/* A bare FORWARD takes every default at once, so it sends the same message
   to the same receiver and resolves back to the method it is in, which
   recurses until the control stack is full: 11.1, trapped so that only the
   code is compared. */
say 'bare' bare()
exit

bare: procedure
  signal on syntax name bareforwarded
  return .Selfish~new~m
bareforwarded:
  return condition('o')~code

::CLASS Selfish
::METHOD m
  forward
