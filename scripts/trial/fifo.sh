cd "$(mktemp -d)"; mkfifo demo
go() { (timeout 6 sh -c "printf '$1' > demo; sleep 1" &) ; ( ulimit -v 8388608; timeout 6 rexx "$OLD/scripts/trial/look.rex" "$PWD/demo" "$2" ) || echo "rc $?"; sleep 1; }
go abcdef 'read nobuffer, chars, 3 3'
go abcdef 'read, chars, 3 3'
go abcdef 'read nobuffer, none, 3 3'
go abcdef 'read nobuffer, lines, 3 3'
go abcdef 'read nobuffer, chars, 1 5'
go abcdef 'read nobuffer, chars, 2 4'
go 'abc\ndef\n' 'read nobuffer, chars, l l'
go 'abc\ndef\n' 'read nobuffer, chars, 1 l'
