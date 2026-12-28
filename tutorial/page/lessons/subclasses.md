# Build on a class

`SUBCLASS` makes a class that starts with everything another class has. It can add methods and
replace those it wants different. Here `circle` and `square` both use the `describe` of `shape`,
which sends `area` to `self`, the object that got the message. Each kind of shape answers in its
own way.

A replaced method can still use the one it replaces: `self~init:super(...)` runs the `init` of the
class above. An `::ATTRIBUTE` makes a variable of the object readable from outside.

```program
do s over (.circle~new(2), .square~new(3))
  s~describe
end

::class shape
::attribute name get
::method init
  expose name
  use arg name
::method describe
  say "A" self~name "of area" self~area

::class circle subclass shape
::method init
  expose radius
  use arg radius
  self~init:super("circle")
::method area
  expose radius
  return 3.14159 * radius ** 2

::class square subclass shape
::method init
  expose side
  use arg side
  self~init:super("square")
::method area
  expose side
  return side ** 2
```

```output
A circle of area 12.56636
A square of area 9
```

## Task

Add a class `rectangle` with a width and a height, and put `.rectangle~new(2, 5)` at the end of the
list in the first line. The program then has a third line of output: `A rectangle of area 10`.

## Hint

Copy the class `square`. Its `init` needs two names after `USE ARG`, with a comma between them, and
both of them after `EXPOSE`, without one.

```answer
do s over (.circle~new(2), .square~new(3), .rectangle~new(2, 5))
  s~describe
end

::class shape
::attribute name get
::method init
  expose name
  use arg name
::method describe
  say "A" self~name "of area" self~area

::class circle subclass shape
::method init
  expose radius
  use arg radius
  self~init:super("circle")
::method area
  expose radius
  return 3.14159 * radius ** 2

::class square subclass shape
::method init
  expose side
  use arg side
  self~init:super("square")
::method area
  expose side
  return side ** 2

::class rectangle subclass shape
::method init
  expose width height
  use arg width, height
  self~init:super("rectangle")
::method area
  expose width height
  return width * height
```

```settings
spec: directives/class.html
```
