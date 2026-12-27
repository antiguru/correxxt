# Your own class

A class describes a kind of object. `::CLASS` starts one, and the `::METHOD` directives after it are
the messages its objects understand. Directives stand at the end of the program, after everything
that runs.

`new` makes an object and sends it `init` with the arguments. `EXPOSE` names the variables that
belong to the object, and each object has its own. Every other variable of a method is gone when the
method ends. `USE ARG` takes the arguments as the objects they are.

```program
mine = .account~new("Ada")
mine~deposit(50)
mine~deposit(25)
yours = .account~new("Grace")
yours~deposit(10)
mine~report
yours~report

::class account

::method init
  expose owner balance
  use arg owner
  balance = 0

::method deposit
  expose balance
  use arg amount
  balance = balance + amount

::method report
  expose owner balance
  say owner "has" balance
```

```output
Ada has 75
Grace has 10
```

## Task

Add a method `withdraw`, which takes an amount off the balance. Where the balance is too small, it
changes nothing and says `Not enough.` Replace the main program with this one:

```rexx
a = .account~new("Ada")
a~deposit(50)
a~withdraw(20)
a~report
a~withdraw(31)
a~report
```

## Hint

Copy `deposit` and give it a new name. An `IF` compares the amount with the balance before anything
changes.

```answer
a = .account~new("Ada")
a~deposit(50)
a~withdraw(20)
a~report
a~withdraw(31)
a~report

::class account

::method init
  expose owner balance
  use arg owner
  balance = 0

::method deposit
  expose balance
  use arg amount
  balance = balance + amount

::method withdraw
  expose balance
  use arg amount
  if amount > balance then say "Not enough."
  else balance = balance - amount

::method report
  expose owner balance
  say owner "has" balance
```

```settings
spec: directives/class.html
```
