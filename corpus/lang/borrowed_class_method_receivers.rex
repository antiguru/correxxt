/* A native method of a class object, such as the NEW of a built-in class, */
/* works on class objects alone: 98.901 on any other object.               */
do class over .array, .queue, .table, .set, .bag, .relation, .directory, -
    .stringTable, .string, .mutableBuffer, .method, .routine, .package, -
    .message, .stem, .supplier, .weakReference, .eventSemaphore, .object, -
    .class, .pointer
  do name over 'NEW', 'OF', 'NEWFILE', 'LOADEXTERNALMETHOD', 'NL', 'ID'
    method = find(class, name)
    if method == .nil then iterate
    if method~scope == .MapCollection then iterate
    plain = .object~subclass('Plain')
    plain~define('BORROWED', method)
    array = .array~subclass('Items')
    array~define('BORROWED', method)
    say class~id name try(plain~new) try(array~new)
  end
end
exit

find: procedure
  use arg class, name
  signal on syntax name none
  return class~instanceMethod(name)
none:
  return .nil

try: procedure
  use arg object
  signal on syntax name failed
  object~borrowed
  return 'ran'
failed:
  return condition('o')~code
