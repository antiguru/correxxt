---
element: "NativeCommandHandler"
kind: class
deviations: [206]
rexxref: "Builtin Classes > Utility Classes > NativeCommandHandler Class; Builtin Classes > Utility Classes > NativeCommandHandler Class > command; Builtin Classes > Utility Classes > NativeCommandHandler Class > kind; Builtin Classes > Utility Classes > NativeCommandHandler Class > name"
---

# NativeCommandHandler

Some command environments are not written in Rexx: the environment `SYSTEM`,
which runs commands in the host's shell, the environments that name a shell,
and those that an application that hosts the interpreter adds. A
`NativeCommandHandler` is the object that stands for one of them, so that a
program can list it, register it again under another name, remove it, and send
it a command from a handler written in Rexx. The class inherits
[`CommandHandler`](commandhandler.md), and the objects answer to the same
class methods as the handlers written in Rexx do. [How a native environment
runs a command](r:env.commands.shell), and [what the environments of a host
are](r:env.commands.names), is specified in the environment chapter. The
examples here use the environment `SYSTEM` and the commands `echo` and `exit`,
which every host's shell has.

## The class

r[class.nativecommandhandler.creation]
`NativeCommandHandler` has the instance methods `command`, `kind` and `name`
besides the methods that every class has. It inherits the mixin class
`CommandHandler`, and its superclass is `Object`: its `superClasses` are
`Object` and `CommandHandler`, in that order ([the hierarchy
rule](r:class.index.hierarchy)). A program does not make these objects: `new`
raises `SYNTAX 97.2` whatever its arguments are. The interpreter makes one for
each native environment and answers it from the class methods of
`CommandHandler` ([`handler`](r:class.commandhandler.handler),
[`handlers`](r:class.commandhandler.handlers),
[`environments`](r:class.commandhandler.environments),
[`register`](r:class.commandhandler.register) and
[`deregister`](r:class.commandhandler.deregister)), and a native environment
always answers the same object, so `==` finds it again. The class may have
private methods besides these; they are not part of this specification.

```rexx
s = ''
do c over .nativecommandhandler~superclasses
  s = s c~id
end
say .nativecommandhandler~id .nativecommandhandler~superclasses~items s~strip
say .nativecommandhandler~queryMixinClass,
  .nativecommandhandler~isSubclassOf(.commandhandler)
h = .commandhandler~handler('system')
say h~class~id h~isA(.commandhandler) h~isA(.nativecommandhandler)
say (h == .commandhandler~handler('SYSTEM')),
  (h == .commandhandler~environments['SYSTEM'])
say .nativecommandhandler~hasMethod('HANDLER') h~hasMethod('HANDLER')
call try '.nativecommandhandler~new'
call try '.nativecommandhandler~new("system")'
call try '.nativecommandhandler~new("system", "REDIRECTING")'
exit
try:
  signal on syntax name bad
  interpret 'x =' arg(1)
  say arg(1) 'no error'
  return
bad: say arg(1) condition('o')~code
  return
```

```output
NativeCommandHandler 2 Object CommandHandler
0 1
NativeCommandHandler 1 1
1 1
1 0
.nativecommandhandler~new 97.2
.nativecommandhandler~new("system") 97.2
.nativecommandhandler~new("system", "REDIRECTING") 97.2
```

## What it knows

r[class.nativecommandhandler.name]
`name` answers the name under which the native environment was added, in upper
case: `SYSTEM` for the environment `SYSTEM`. It is a property of the
environment, not of the name that a program uses for it, so it does not change
when the object is registered under another name. The method sends no message.

```rexx
h = .commandhandler~handler('system')
say h~name .commandhandler~handler('SyStEm')~name
say .commandhandler~register('spec_nch_alias', h)~isNil
say .commandhandler~handler('spec_nch_alias')~name h~name
x = .commandhandler~deregister('spec_nch_alias')
```

```output
SYSTEM SYSTEM
1
SYSTEM SYSTEM
```

r[class.nativecommandhandler.kind]
`kind` answers a string that tells how the native environment was added. It is
`REDIRECTING` for the environments of the interpreter itself, `SYSTEM` and the
shells among them, and for any that a host application added as a handler that
supports `ADDRESS ... WITH` redirection ([the redirection
rules](r:instr.address.with.syntax)); `DIRECT` for one a host application
added as a handler that does not support redirection; and `SUBCOM` for a
handler of the older subcommand interface of the host. A program cannot add a
native environment, so the examples can only show `REDIRECTING`. The method
takes no argument (`SYNTAX 88.922`).

```rexx
h = .commandhandler~handler('system')
say h~kind h~kind~class~id
signal on syntax name bad
x = h~kind(1)
bad: say condition('o')~code
```

```output
REDIRECTING String
88.922
```

## Sending a command

r[class.nativecommandhandler.command]
`command(command, caller)` sends `command` to the native environment as if the
code that sent the command that `caller` stands for had sent it: the environment
runs it with the variables of that code and with the redirections of its
`ADDRESS ... WITH`, under the name that
[`name`](r:class.nativecommandhandler.name) answers, and the method answers the
return code of the command. A condition that the environment raises, ERROR for a
return code other than zero or FAILURE for a command that could not be run,
becomes a condition of the command that `caller` stands for, which the code that
sent it traps as it does for any command; the handler that called `command` does
not see it. That condition is one a handler written in Rexx raised: its object
has `RC` and no `RESULT` entry
([`raise`](r:class.commandcontext.raise)). `caller` is the [`CommandContext`](commandcontext.md) that a handler
gets for the command it is running. Both arguments are required
(`SYNTAX 93.901`) and a third raises `SYNTAX 93.902`, as the command
`echo third` of the example shows. What the method does with another object as
`caller` is not specified. This is how a handler written in Rexx forwards a
command to the native environment that it covers. The example covers `SYSTEM`
with a handler that writes the command and forwards it, runs a command with its
output and error redirected, shows the error for a third argument, and shows
ERROR reaching the code that sent the command. What a forwarded command and the
handler each read of a redirected input is [the forwarding
rule](r:class.commandinput.forwarded).

```rexx
sys = .commandhandler~handler('system')
x = .commandhandler~register('system', .logger~new(sys))
address system 'echo forwarded'
say 'rc' rc
address system 'echo third'
address system 'echo out; echo err >&2; exit 4',
  with output stem o. error stem e.
say 'rc' rc 'o.0' o.0 o.1 'e.0' e.0 e.1
signal on error name caught
address system 'exit 3'
say 'not reached'
caught: say 'trapped' condition('c') rc condition('d') condition('o')~hasIndex('RESULT')
call off error
x = .commandhandler~deregister('system')
say x~class~id (x == sys)
signal on syntax name bad
y = sys~command('echo x')
bad: say condition('o')~code
::class logger inherit CommandHandler
::method init
  expose below
  use arg below
::method command
  expose below
  use arg command, caller
  say 'log:' command
  if command == 'echo third' then do
    signal on syntax name extra
    return below~command(command, caller, 3)
  end
  return below~command(command, caller)
  extra: say 'extra' condition('o')~code
  return 0
```

```output
log: echo forwarded
forwarded
rc 0
log: echo third
extra 93.902
log: echo out; echo err >&2; exit 4
rc 4 o.0 1 out e.0 1 err
log: exit 3
trapped ERROR 3 exit 3 0
LOGGER 0
93.901
```

r[class.nativecommandhandler.command.wait]
While the forwarded command runs, the other activities of the program go on, as
they do while a command that is issued directly runs, and they may use the
`CommandContext` of the command as far as [its own
rules](r:class.commandcontext.valid) let them. In the example another activity
wakes and asks the context for its environment, and writes both before the
command ends.

```rexx
h = .passon~new
x = .commandhandler~register('spec_nch_wait', h)
m = .other~new~start('look', h)
address spec_nch_wait 'sleep 2; echo the command ends'
say 'rc' rc
x = m~result
::class passon inherit CommandHandler
::attribute context unguarded
::method command unguarded
  expose context
  use arg command, context
  return .commandhandler~handler('system')~command(command, context)
::class other
::method look
  use arg h
  call SysSleep 0.5
  say 'another activity sees' h~context~environment
```

```output
another activity sees SPEC_NCH_WAIT
the command ends
rc 0
```

> **Note.** The example uses the command `sleep`, which a Unix shell has.

## Covering and removing

r[class.nativecommandhandler.environment]
A native environment is an environment like any other for the class methods of
`CommandHandler`. [`register`](r:class.commandhandler.register) with its name
covers it, so that commands go to the new handler, and answers its
`NativeCommandHandler`; the object answers `register` too, so it can be
registered under another name, where commands sent to that name reach the
environment, and the environment name in their context is the new name.
[`deregister`](r:class.commandhandler.deregister) takes a handler written in
Rexx away and brings the native environment back into use, and when it takes
the native one itself, the name is no longer an environment of this
interpreter instance: a command sent to it raises FAILURE with the return code
`30`. The object that `deregister` answered can be registered again, which
restores the environment. Nothing outside the interpreter instance changes.
The examples cover `SYSTEM` and uncover it, then remove it and restore it.

```rexx
sys = .commandhandler~handler('system')
say .commandhandler~register('spec_nch_other', sys)~isNil
address spec_nch_other 'echo through another name'
say 'rc' rc
x = .commandhandler~deregister('spec_nch_other')
say .commandhandler~register('system', .quiet~new)~class~id
say .commandhandler~handlers('system')~items,
  .commandhandler~handlers('system')[2]~name
address system 'echo hidden'
say 'rc' rc
say .commandhandler~deregister('system')~class~id
address system 'echo visible'
say 'rc' rc
x = .commandhandler~deregister('system')
say x~class~id .commandhandler~handler('system')~isNil
signal on failure name gone
address system 'echo not run'
gone: say condition('c') rc
signal off failure
say .commandhandler~environments~hasIndex('SYSTEM')
say .commandhandler~register('system', sys)~isNil
address system 'echo restored'
say 'rc' rc (.commandhandler~handler('system') == sys)
::class quiet inherit CommandHandler
::method command
  return 5
```

```output
1
through another name
rc 0
NativeCommandHandler
2 SYSTEM
rc 5
QUIET
visible
rc 0
NativeCommandHandler 1
FAILURE 30
0
1
restored
rc 0 1
```

r[class.nativecommandhandler.copy]
`copy` answers a new `NativeCommandHandler` for the same native environment: it
is not the object that `handler` answers, but it has the same `name` and `kind`,
and a command sent to it, directly or through a name it is registered under,
runs in that environment as with the original. In the example the copy is
registered under a name of its own, and a handler written in Rexx sends it a
command with `command`.

```rexx
sys = .commandhandler~handler('system')
k = sys~copy
say (k == sys) k~class~id k~kind k~name
say .commandhandler~register('spec_nch_copy', k)~isNil
address spec_nch_copy 'echo through the name'
say 'rc' rc
x = .commandhandler~deregister('spec_nch_copy')
x = .commandhandler~register('spec_nch_fwd', .forward~new(k))
address spec_nch_fwd 'echo through command; exit 2'
say 'rc' rc
x = .commandhandler~deregister('spec_nch_fwd')
::class forward inherit CommandHandler
::method init
  expose target
  use arg target
::method command
  expose target
  use arg command, caller
  return target~command(command, caller)
```

```output
0 NativeCommandHandler REDIRECTING SYSTEM
1
through the name
rc 0
through command
rc 2
```

## Deviations

r[class.nativecommandhandler.deviation.206]
The `kind` and `name` methods of `NativeCommandHandler` use the object's state,
and each raises `SYNTAX 98.907` where it is given to an object that is not a
`NativeCommandHandler`, as [the Object rule](r:class.object.deviation.206) says.
`command` checks its arguments and sends the receiver a message of the class,
and runs wherever it is given. ooRexx raises `SYNTAX 98.907` for a borrowed
`kind`, and a borrowed `name` answers `NAME`.

```rexx
call try .nativeCommandHandler~method('KIND')
call try .nativeCommandHandler~method('NAME')
exit
try:
  o = .object~enhanced(.directory~of(('X', arg(1))))
  signal on syntax name bad
  say o~x
  return
bad: say 'SYNTAX' condition('o')~code
  return
```

```output
SYNTAX 98.907
SYNTAX 98.907
```

r[class.nativecommandhandler.command.halt]
A HALT that a signal asks for while `command` waits for the command it forwards
ends the wait as it ends the wait for a command issued directly ([the
rule](r:conc.halt.deviation.10)), and it is a HALT of the code that issued the
command that `caller` stands for, which takes it at the end of the clause that
issued the command, as one asked for while that clause runs ([the
rule](r:conc.halt.sent)): a `SIGNAL ON HALT` trap there takes it at that
clause, a `CALL ON HALT` trap calls its handler as for any HALT asked for while
a clause runs, and with no trap it is `SYNTAX 4.1` of that clause. The handler
sees no condition: `command` answers the return code, and the handler runs to
its end before that code takes the HALT. A HALT asked for while the interpreter
makes the `CommandContext` for a command that it sends to a handler written in
Rexx is that code's too. A signal while the handler itself waits, as in
`SysSleep`, asks for a HALT of the handler, as for any code that waits ([the
signal rule](r:conc.halt.signal)). In the example the handler traps HALT and
SYNTAX and takes neither, and the program's `CALL ON HALT` trap is called after
the clause that follows the command.

```rexx
f = SysTempFileName('nch-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
call on halt name h
x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))
address system 'kill -INT $PPID; sleep 1'
say 'the program goes on'
exit
h: say 'halted at' sigl
return
::class fwd inherit CommandHandler
::method init
  expose below
  use arg below
::method command
  expose below
  use arg command, caller
  signal on halt name stopped
  signal on syntax name stopped
  r = below~command(command, caller)
  say 'the handler goes on'
  return r
stopped:
  say 'the handler took' condition('c')
  return 'stopped'
::END
```

```output
the handler goes on
the program goes on
halted at 4
```

> **Note.** As in the examples of [the signal rule](r:conc.halt.signal), a
> second interpreter runs the program that sends the signal; its text is the
> `::RESOURCE`. The command sends the signal to that interpreter, its parent,
> and then sleeps, so that the signal comes while `command` waits for it.
