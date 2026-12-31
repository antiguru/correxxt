/* provide.xml `chi`: the direct superclass of some built-in classes, and all the
   superclasses of Array and String, each of which inherits a mixin class. */
say 'root' .Object~superClass
say 'collection' .Collection~superClass~id
say 'ordered' .OrderedCollection~superClass~id
say 'array' .Array~superClass~id
say 'array-superclasses' .Array~superClasses~makeString('L', ' ')
say 'circularqueue' .CircularQueue~superClass~id
say 'string' .String~superClasses~makeString('L', ' ')
say 'stream' .Stream~superClass~id
