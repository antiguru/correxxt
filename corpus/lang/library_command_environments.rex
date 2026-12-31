/* The environments that TestAddCommandEnvironment of orxfunction makes with
   AddCommandEnvironment. A direct handler answers -1 and refuses a
   redirection, a redirecting one answers a digit for each stream that is
   redirected, and the I/O handler answers a question about the redirections
   with the .true or the .false object. Making an environment again replaces
   its handler, and one can take the name of an environment that exists,
   whatever the case it is written in. */
settings = .array~of("input normal", "input stem birds.", "output using (nest)", -
  "error using (nest)", "input using ('owl') output using (nest)", -
  "error using (egg) input using ('owl')", "output using (nest) error using (egg)", -
  "output using (nest) error using (egg) input using ('owl')", -
  "output using (nest) error using (nest)", -
  "input stem birds. output stem heard. error stem heard.")

call TestAddCommandEnvironment "rc-direct", "direct"
call TestAddCommandEnvironment "rc-redirecting", "redirecting"
do env over .array~of("rc-direct", "RC-Direct", "rc-redirecting")
  say env
  say "  no WITH:" reply(env, "chirp") "and .RS" rs
  do with item w over settings
    say " " w":" reply(env, "chirp", w)
  end
end

call TestAddCommandEnvironment "rc-redirecting", "direct"
call TestAddCommandEnvironment "bash", "direct"
do env over .array~of("rc-redirecting", "bash", "BASH")
  say env "is direct now:" reply(env, "exit 7") "and" reply(env, "exit 7", settings[3])
end

call TestAddCommandEnvironment "io", "redirecting"
questions = .array~of("ISREDIRECTIONREQUESTED", "INPUTREDIRECTED", -
  "OUTPUTREDIRECTED", "ERRORREDIRECTED", "AREOUTPUTERRORTHESAME", "NOQUESTION")
do q over questions
  answers = nameOf(reply("io", q))
  do with item w over settings
    answers = answers nameOf(reply("io", q, w))
  end
  say q":" answers "and .RS" rs
end
exit

/* What RC is after `command`, which leaves .RS in RS, or the code of the error
   it raised. */
reply: procedure expose rs
  use arg env, command, with = ""
  signal on syntax name refused
  birds.0 = 1
  birds.1 = "wren"
  nest = .array~new
  egg = .array~new
  clause = "address value env"
  if with \== "" then clause = clause "with" with
  interpret clause
  command
  rs = .rs
  return rc
refused:
  return "error" condition("O")~code

nameOf: procedure
  use arg value
  select case value~identityHash
    when .true~identityHash then return "yes"
    when .false~identityHash then return "no"
    otherwise return "'"value"'"
  end

::routine TestAddCommandEnvironment EXTERNAL "LIBRARY orxfunction TestAddCommandEnvironment"
