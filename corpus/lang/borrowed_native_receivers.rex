/* Which objects each native method of a built-in class accepts as its */
/* receiver, where DEFINE gives it to a class: for every method, the   */
/* classes whose instances don't raise 98.901.                         */
receivers = .array~new
do name over ('Object Array Queue CircularQueue List Table IdentityTable' -
    'StringTable Directory Properties Set Bag Relation Stem String' -
    'MutableBuffer Supplier Method Routine Package Message WeakReference' -
    'EventSemaphore MutexSemaphore TimeSpan Class')~makeArray(' ')
  receivers~append(name)
end
-- how to make an instance, where NEW takes arguments
.local~arguments = .directory~new
.arguments['CircularQueue'] = .array~of(3)
.arguments['String'] = .array~of('abc')
.arguments['Supplier'] = .array~of(.array~of(1), .array~of(2))
.arguments['Method'] = .array~of('m', 'return 1')
.arguments['Routine'] = .array~of('r', 'return 1')
.arguments['Package'] = .array~of('p', 'nop')
.arguments['Message'] = .array~of('abc', 'length')
.arguments['WeakReference'] = .array~of('abc')
.arguments['TimeSpan'] = .array~of(0, 1, 0)

do from over .Array, .Queue, .List, .Table, .IdentityTable, .StringTable, -
    .Directory, .Set, .Bag, .Relation, .Stem, .String, .MutableBuffer, -
    .Supplier, .Method, .Routine, .Package, .Message, .WeakReference, -
    .EventSemaphore, .MutexSemaphore, .Class, .Pointer, .Buffer, -
    .StackFrame, .RexxContext, .VariableReference
  names = .array~new
  do with index name over from~methods(from)
    names~append(name)
  end
  accepted = .table~new
  do name over names~sort
    -- these wait, start or halt an activity, or run once
    if wordpos(name, 'WAIT RESULT HALT UNINIT REPLY REPLYWITH START STARTWITH') > 0 then iterate
    -- these send their receiver messages and use no state of it
    if wordpos(name, 'DIFFERENCE INTERSECTION PUTALL SUBSET UNION XOR') > 0 then iterate
    if name~startsWith('CORREXXT_') then iterate
    fits = ''
    do receiver over receivers
      if accepts(from, name, receiver) then fits = fits receiver
    end
    if \accepted~hasIndex(fits) then accepted[fits] = ''
    accepted[fits] = accepted[fits] name
  end
  do fits over accepted~allIndexes~sort
    say from~id':' accepted[fits]~strip '=>' fits~strip
  end
end
exit

accepts: procedure
  use arg from, name, receiver
  if receiver = 'Class' then do
    meta = .class~subclass('Borrower')
    meta~define('BORROWED', from~method(name))
    object = .object~subclass('Borrowing', meta)
  end
  else do
    class = .environment[receiver~upper]~subclass('Borrower')
    class~define('BORROWED', from~method(name))
    arguments = .arguments[receiver]
    if arguments == .nil then object = class~new
    else object = class~sendWith('NEW', arguments)
  end
  signal on any name failed
  object~borrowed
  return .true
failed:
  return condition('o')~code \== 98.901
