/* provide.xml `usingcl`: SUBCLASS and MIXINCLASS sent to a class answer a new
   class below it, which can then INHERIT a mixin class like any other. */
stamped = .object~mixinClass("Stamped")
ledger = .queue~subclass("Ledger")~~inherit(stamped)
say 'mixin-base' stamped~baseClass~id
say 'subclass-of' ledger~superClass~id
say 'superclasses' ledger~superClasses~makeString('L', ' ')
say 'default-superclass' .object~subclass("Loose")~superClass~id
