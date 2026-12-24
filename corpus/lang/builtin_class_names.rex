/* How the built-in classes are found, their order among the subclasses of Object, and all classes in
   .environment, where a class that is new in ooRexx shows. */
do name over builtin()~~append('Integer')~~append('NumberString')
  say name '=>' .environment~hasIndex(name) .environment~hasIndex(name~upper) try("answer = value('.'object)~class~id", name) -
    try("answer = ('.'object)~class~id", name) .local~hasIndex(name) (.context~package~findClass(name) == .nil)
end
say 12~class~id (1/3)~class~id (1 + 1)~class~id 1e5~class~id ''~class~id
say .rexxinfo~class~id .rexxinfo~class~class~id try("answer = .rexxinfo~class~new")
say (12~class == .string) ((1/3)~class == .string)
known = .set~new
do name over builtin(); known~put(name); end
line = ''
do c over .object~subclasses
  if known~hasIndex(c~id) then line = line c~id
end
say 'subclasses of Object =>'line
do c over .array~of(.string, .array, .set, .bag, .stem, .supplier, .message, .class)
  line = ''; do s over c~subclasses; line = line s~id; end
  say 'subclasses of' c~id '=>'line
end
names = .array~new
do name over .environment~allIndexes
  if .environment[name]~isA(.class) then names~append(name)
end
say 'classes in .environment =>' names~~sort~makeString('line', ' ')

/* The built-in classes, the class of .RexxInfo last. */
::routine builtin
  use arg answer = 'names'
  names = .array~of('Object','Class','String','Array','Queue','IdentityTable','Table','StringTable','Set','Directory','Relation','Bag','List','Message','Method','Routine','Package','RexxContext','VariableReference','EventSemaphore','MutexSemaphore','Stem','MutableBuffer','Supplier','Pointer','Buffer','WeakReference','StackFrame')
  if answer == 'names' then return names~~append('RexxInfo')
  classes = .array~new
  do name over names
    classes~append(.environment~entry(name))
  end
  return classes~~append(.rexxinfo~class)

/* The error of a piece of code, or its answer. */
::routine try
  use arg code, object = .nil, class = .nil
  signal on syntax
  signal on nomethod
  answer = '(none)'
  interpret code
  if answer~isA(.string) then return answer
  return 'an object of' answer~class~id
  syntax: return 'error' condition('o')~code
  nomethod: return 'nomethod'
