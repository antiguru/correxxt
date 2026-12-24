/* What each built-in class answers about itself, and the methods that its instances have from it. */
classes = builtin('classes')
do counter n name over builtin()
  class = classes[n]
  say name '=>' class~id '|' class~defaultName '|' class~objectName '|' class
  say name 'class, metaclass, baseclass =>' class~class~id class~metaclass~id class~baseclass~id
  line = ''
  do s over class~superclasses; line = line s~id; end
  say name 'superclasses =>'line
  say name 'mixin, metaclass, abstract =>' class~queryMixinClass class~isMetaclass class~isAbstract
  say name 'package =>' (class~package == .object~package)
  methods = class~methods(.nil)
  answers = .directory~new
  do while methods~available
    answers['+'methods~index] = methods~item
    methods~next
  end
  do method over sorted(class~methods(.nil))
    m = answers['+'method]
    say name shown(method) '=> guarded' m~isGuarded 'private' m~isPrivate 'package' m~isPackage 'protected' m~isProtected -
      'constant' m~isConstant 'attribute' m~isAttribute 'abstract' m~isAbstract 'scope' m~scope~id 'source' m~source~items
  end
end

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

/* The names in the supplier, sorted, without those that only this interpreter's library has. */
::routine sorted
  use arg supplier
  names = .array~new
  do while supplier~available
    if supplier~index~caselessPos('CORREXXT_') \= 1 then names~append(supplier~index)
    supplier~next
  end
  return names~~sort

/* A blank and the null string made visible. */
::routine shown
  use arg name
  select
    when name == '' then return '(null)'
    when name == ' ' then return '(blank)'
    otherwise return name
  end
