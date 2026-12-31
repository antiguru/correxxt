call TestAddCommandEnvironment "rc-condition", "condition"
do condition over "USER STORM", "NOTREADY", "ERROR"
  say condition
  do options over "", "error syntax", "failure syntax", "notready syntax"
    say "  ["options"]"
    do trap over "", "call on", "signal on"
      source = .array~of("address 'rc-condition'" "'"condition"'", "return 'went on' rc", -
        "heard:", ".local~heard = 'heard' condition('C') condition('D')", "return 'left' rc")
      if trap \== "" then source[1] = trap condition "name heard;" source[1]
      if options \== "" then source~append("::options" options)
      .local~heard = "no handler"
      say "    trap ["trap"]:" run(source)"," .heard
    end
  end
end
exit
run: procedure
  signal on syntax
  r = .routine~new("case", arg(1))
  return r~call
syntax:
  return 'SYNTAX' condition('O')~code
::requires 'FUNCTIONPackage.cls'
