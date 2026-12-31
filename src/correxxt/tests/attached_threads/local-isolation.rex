use arg mode
if mode = 'check' then do
  if .local~hasIndex('MARKER') then return 'marker leaked'
  if .stdin~state \== 'READY' | .stdout~state \== 'READY' | .stderr~state \== 'READY' then return 'stream-state'
  if .input~current \== .stdin then return 'input-route'
  if .output~current \== .stdout then return 'output-route'
  if .error~current \== .stderr then return 'error-route'
  if .debuginput~current \== .input then return 'debug-route'
  if .traceoutput~current \== .error then return 'trace-route'
  if .output~objectName \== 'The OUTPUT monitor' then return 'output-name'
  if .stdque~get \== 'SESSION' then return 'queue-name'
  if .syscargs~dimension \== 0 | .syscargs~items \== 0 then return 'args'
  return 'clean'
end
if mode = 'mutate' then do
  .local~marker = 'private'
  .output~objectName = 'private output'
  .output~destination(.stderr)
  old = .stdque~set('PRIVATE')
  .syscargs~append('private')
  if .output~current \== .stderr | old \== 'SESSION' then return 'mutation failed'
  return 'mutated'
end
if mode = 'dirty' then do
  if .local~marker \== 'private' | .output~objectName \== 'private output' | .output~current \== .stderr | .syscargs[1] \== 'private' | .stdque~get \== 'PRIVATE' then return 'mutation lost'
  return 'dirty'
end
return 'unexpected'
