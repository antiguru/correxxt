/* The NEW of Object, reached past the NEW of a class: 93.967 for a */
/* class made from one whose instances only its own NEW makes.      */
do name over .environment~allIndexes~sort
  class = .environment[name]
  if \class~isA(.Class) then iterate
  sub = class~subclass('Sub')
  say name try(sub, .class) try(sub, .object) try(sub~subclass('Below'), .object)
end
exit

try: procedure
  use arg class, scope
  signal on syntax name failed
  object = .Message~new(class, .array~of('NEW', scope))~send
  return 'made' object~class~id
failed:
  return condition('o')~code
