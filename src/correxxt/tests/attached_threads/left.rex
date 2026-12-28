/* Answers what an earlier instance could have left behind, and leaves it. */
found = .array .environment~hasIndex('LEFT') .local~hasIndex('LEFT') -
  .object~subclasses~items .stream~new('x')~hasMethod('left') .context~package~classes~items
.array~objectName = 'a changed class'
.environment~left = 'left'
.local~left = 'left'
signal on syntax
.stream~define('left', .methods~left)
found = found 'defined'
syntax:
.left~new
return found 'left:' .array .environment~left .local~left
::method left
  return 'left'
::class left subclass object
::method uninit
