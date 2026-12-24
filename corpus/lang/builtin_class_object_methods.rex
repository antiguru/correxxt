/* The methods that the built-in class objects have of their own, and what else the class objects find. */
classes = builtin('classes')
do counter n name over builtin()
  class = classes[n]
  own = class~instanceMethods(class)
  answers = .directory~new
  do while own~available
    answers['+'own~index] = own~item; own~next
  end
  do method over sorted(class~instanceMethods(class))
    m = answers['+'method]
    say name shown(method) '=> guarded' m~isGuarded 'private' m~isPrivate 'protected' m~isProtected 'scope' m~scope~id
  end
  do from over .array~of(.object, .class)
    line = ''
    do method over sorted(class~instanceMethods(from))
      if method \== 'NEW' then line = line shown(method)
    end
    say name 'from' from~id '=>'line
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
