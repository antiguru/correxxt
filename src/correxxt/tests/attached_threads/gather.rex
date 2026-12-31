/* Forty calls of a library block until all of them are under way. */
workers = .array~new
do 40
  workers~append(.worker~new~start('calls'))
end
least = 40
do worker over workers
  least = min(least, worker~result)
end
say least 'at once'
::requires 'attach' LIBRARY
::class worker
::method calls
  return AtGather(40)
