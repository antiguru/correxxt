# Extension libraries

`rxmath`, `rxregexp`, `rxunixsys`, `rxsock`, `hostemu` and `oosockets` are built into the
interpreter as Rust internal packages: naming them binds to Rust before any `dlopen`, and no `.so`
is involved. The Rexx packages that ship with them (`rxregexp.cls`, `socket.cls`,
`streamsocket.cls`, `mime.cls`, `smtp.cls`, `oosockets.cls`) are written for correxxt and compiled
into the interpreter (`src/correxxt/src/packages.rs`). A `::REQUIRES` finds one only after every
search route has missed, so a file of that name on the search path is loaded in its place, but where
one of these packages requires another, it finds that one before any file. `logicalwrapper.cls`,
`json.cls`, `yaml.cls`, `csvStream.cls`, `dateparser.cls`, `checksum.cls` and `rxftp.cls` are
written for correxxt in the same way and belong to no library. The Rust routines such a package calls are in one
internal library, `correxxt_packages`, whose name no library of a program has. `oosockets` and
`oosockets.cls` are nightly-only: the stable build has neither, though their code is compiled into
it (`experimental.md`, Nightly-only packages). `orxncurses` stays a C extension, built unmodified
from `third_party/ooRexx` against `include/` by `scripts/build-extensions.sh` and loaded through the
native API. Only the upstream tier of the tests builds it, and ooRexx's `hostemu` with it, which the
tests load under another name to check the classic API with it.

OS calls go through `rustix` or safe crates (`nix`, `dns-lookup`, `if-addrs`). The granted `unsafe`
is `api/src/crypt.rs` (`SysCrypt`'s call of the system), `correxxt/src/builtin/rxsock_sys.rs` (raw
socket options on a borrowed descriptor), `set_disposition` and `send` in `correxxt/src/signal.rs`
for `SysSignal` and `SysKill`, and `correxxt/src/host/sys.rs` for `SysSetuid`'s `setgroups` and
`SockSelect`'s descriptor table on macOS.

## D11. RexxUtil

correxxt must provide the [RexxUtil routines available on the host](../../spec/src/rexxutil/index.md#availability)
as an internal package. Calling one requires neither registration nor a library directive.
The interpreter must search routines in the program and public routines in required packages
before RexxUtil, and external files after it. A macro registered for search before functions
takes precedence over RexxUtil, while one registered for search after functions does not.

## Shared conventions

* A package library loads whole, by `::requires 'name' LIBRARY`, `Package~loadLibrary` or
  `RxFuncAdd`. The name is case-sensitive. Once loaded, every routine is callable from every
  package and `RxFuncQuery` answers 0 for each. `RxFuncAdd`'s procedure argument is ignored, so
  aliases do not work; `RxFuncDrop` of a library routine answers 1 and the routine stays.
* Typed arguments convert in order before the routine runs; the first failure raises 88.901
  (missing), 88.922 (too many), 88.907 (32-bit integer), 88.905 (positive whole number) or 88.921
  (double).
* A routine that rejects its converted input raises 40.1 with the name as called,
  uppercased, as its insert. This document calls that a routine failure.
* Where ooRexx crashes, correxxt raises a Rexx error instead (a Deviation): 98.901 for a
  RegularExpression with no compiled pattern or after `uninit`, 40.1 for an unknown group in
  `SysGetgrnam`/`SysGetgrgid`, a non-numeric `SockSelect` stem entry, or a `SockGetHostId` with no
  qualifying interface.
* Tracebacks through the rewritten `.cls` packages show their own line numbers (a Deviation).
* `SysGeterrno` and `SockSock_Errno` report the errno of their own library's last call on this
  thread, or 0; the interpreter's own I/O does not change it.

## rxmath

`RxCalcPi`, `RxCalcSqrt`, `RxCalcExp`, `RxCalcLog`, `RxCalcLog10`, `RxCalcSinH`, `RxCalcCosH`,
`RxCalcTanH`, `RxCalcPower`, the trigonometric `RxCalcSin`, `Cos`, `Tan`, `Cotan` and their arcs,
plus `MathLoadFuncs` (prints a banner only when given an argument) and `MathDropFuncs`.

* **Inputs** are doubles: a Rexx number, converted from all its digits whatever `NUMERIC DIGITS`
  is, or exactly `nan`, `+infinity`, `-infinity` (lower case). Overflow becomes infinity.
* **Precision** is a positive whole number capped at 16; omitted, the caller's `DIGITS`, capped.
* **Units** (trig only): first letter `D`, `R` or `G` (grades), default degrees; anything else is
  88.916, checked after the typed arguments.
* **Rendering.** `nan`, `+infinity`, `-infinity`; otherwise format with `%.*g` at precision + 2,
  then round that decimal text half-up to the precision and show it as Rexx would under that
  `DIGITS` in scientific form, whatever the caller's form. Rounding is on the text, twice:
  `RxCalcPower(10,9)` is `1.00000000E+9`, `RxCalcPower(1.05,1,2)` is `1.1`.
* **Values** are glibc `libm`'s for the named operation.
* **Degrees and grades** are reduced before the library call so multiples of a right angle are
  exact: `a = fmod(|angle|, 360)` picks the nearest multiple of 90 degrees and a reduced angle in
  [-45, 45] (with sine and cosine swapped or negated to match), and the radian conversion `r * pi / 180` is done in x87 extended precision before rounding to
  double. `RxCalcSin(30,16)` is `0.5` only because of that. Arc results convert back the same way.
  Cotangent is `1/tan`, giving signed infinities at multiples of 180.

## rxregexp

The library holds native methods used only by `rxregexp.cls`, whose public class is
`RegularExpression`: `new([pattern [, MINIMAL|MAXIMAL]])`, `parse`, `match`, `pos`, `position`,
`uninit`.

* **Patterns** are bytes, ending at the first NUL. Alternation `|` binds loosest; a term is a
  sequence of factors; a factor is an atom with at most one of `*`, `+` or `{n}` (n at least 2,
  read the way `atoi` reads it). Atoms: `?` any byte, `\b` the byte literally, `(...)` a group, a
  `[...]` set, or any other byte as itself. There are no anchors and no case folding.
* **Sets** may be negated with a leading `^`, and hold escaped bytes, `:NAME:` classes (ASCII C
  locale), ranges and literal bytes. A range `b0-b1` holds the bytes, as values 0 to 255, from
  the lower end to the upper, both included, so `[c-a]` is `{a,b,c}`; after a class name the
  range starts at its closing colon, which is left out unless the other end is below it.
* **Parsing stops quietly** at the first byte that cannot continue a complete expression: `a)`
  compiles as `a`, and a second quantifier ends the pattern (`a**` is `a*`).
* **Compile errors** are codes 1 to 7 (unexpected symbol, missing `)`, bad set, unexpected end, bad
  count, bad class name, groups nested more than 1000 deep). `new` raises 38 for a bad pattern and 93 for a bad match type; `parse`
  returns the code. After an error the object matches everything at position 0.
* **Repetition counts** whose automaton would pass 2,000,000 states are error 5 (a Deviation).
* **Meaning.** Alternation and repetition have their standard meaning, and every pattern compiles
  and matches in bounded time and memory. ooRexx uses memory until it is killed on a count too
  large to build, where correxxt answers error 5 (Deviation 87).
* **match** in MAXIMAL mode needs the whole subject (a NUL in the subject also ends it); in MINIMAL
  mode any prefix, `position` being the shortest. On failure `position` is the longest prefix any
  partial match consumed.
* **pos** finds the leftmost start of the shortest match; MAXIMAL mode then extends from that start
  as far as a whole match reaches. So `b+` on `abbbc` is start 2 with end 4 (MAXIMAL) or 2
  (MINIMAL).
* `position` answers the string `!POS` until the first `parse`, `match` or `pos`.

## rxunixsys

Not loaded by default. Thin wrappers over POSIX calls: process and identity (`SysGetpid`,
`SysSetsid`, `SysKill`, `SysSignal`, `SysUmask`, the uid and gid getters and setters), files
(`SysSymlink`, `SysChown`, `SysChmod`, `SysStat`, `SysGetdirlist`, `SysAccess`, `SysMkdirUnix`, ...),
users and groups (`SysGetpwnam`, `SysGetgrgid`, ...), services, `SysUname`, extended attributes,
and `SysGeterrno`/`SysGeterrnomsg`.

* A routine returns the OS call's result as is (−1 on failure) and never raises because the call
  failed; the cause is read with `SysGeterrno`.
* Option arguments select by first letter, caselessly; an unknown letter or an empty argument is a
  routine failure. A missing user, file or service answers `""`.
* `SysChmod` takes exactly a 9-character `rwx` string with `s`/`S`/`t`/`T`; `SysStat`'s `P` option
  answers an `ls -l` style string; times are local `YYYY-MM-DD HH:MM:SS`.
* `SysGettid` answers the `pthread_self()` value, not the kernel thread id.
* `SysGeterrnomsg` answers `Ok` for 0 and the platform's `strerror` text otherwise, read at run time.
* `SysSignal` with SIGCHLD ignored makes a command's return code −10.
* `SysWordexp` reads quoted word lists and expands simple environment variables inside double
  quotes. Other expansions, including command substitution, raise 40.1 (Deviation 90).
* `SysCrypt` calls the system's `crypt_r`, whose library (`libcrypt.so.2`, then `libcrypt.so.1`) is
  loaded with `rxunixsys`: a release binary does not need it to start. The other activities run
  while it hashes. Without the library `rxunixsys` loads without `SysCrypt`, as an ooRexx built
  without one has it. macOS has no `crypt_r`, so the call there is `crypt`, one at a
  time; it makes the DES hashes alone, so formats such as SHA-512 do not work there. A comparison
  needs an ooRexx built with `crypt.h` and the crypt library there.

## rxsock

IPv4 only; a socket is its descriptor number.

* Routines set `errno` (a symbolic name for socket errors, otherwise decimal) and `h_errno` (0)
  in the caller's variable pool, so a method that exposes `errno` sees it.
* Stem arguments name a stem in the caller; a tail after the dot becomes a prefix on every element
  name (`'c.x'` uses `C.XFAMILY`). An unnameable stem makes the routine return 0 and do nothing.
* Address stems hold `FAMILY`, `PORT` (mod 65536) and `ADDR` (classic `inet_aton` text, so
  `127.1` works; `INADDR_ANY`); an unset element zeroes the whole address.
* Host lookups go through the system's resolver (`getaddrinfo`, `getnameinfo`), so every source
  the host's name service configuration names is consulted; addresses come in the resolver's
  order and lookups report no aliases, both of which the specification leaves open.
* Socket options map the `SO_*` names to their Linux numbers; timeouts are in milliseconds;
  `SO_LINGER` is `onoff seconds`.
* Blocking calls block only the calling activity. A blocking socket's accept and receives give up
  after `SO_RCVTIMEO` (−1, errno 11), connect after `SO_SNDTIMEO` (−1, errno 115). On Unix a
  blocking send waits for room until all its bytes are sent, a try fails or `SO_SNDTIMEO` passes,
  and answers the count sent where any was, leaving an error the socket holds for the next call.
  On Windows a blocking send answers its first try unless that try would block; then it waits for
  room or `SO_SNDTIMEO` and answers one more try, which can send only part of its bytes. A
  halting signal ends a blocked send, which answers the count sent where any was (errno 0), and
  raises HALT after it. A close from another activity ends the waits on the socket without
  looking at its number again (Deviation 204): an accept, select or connect answers as for a
  closed socket, a send the count it sent where it sent any and as for a closed socket where
  not, and a receive end-of-stream.
* `SockSelect` rewrites each participating stem to its ready sockets in order.
* `SockGetHostId` examines every interface, the last included (Deviation 217).
* The interpreter's own descriptors sit at 1000 and above (`correxxt_rxapi::reserved`); rxsock and
  rxunixsys answer errno 9 for them, as for a closed descriptor.

## oosockets

The natives of `oosockets.cls`, under `src/correxxt/src/builtin/oosockets/`. The package binds
every documented method it implements natively straight to a library method (`::METHOD ...
EXTERNAL "LIBRARY oosockets ..."`), so no private helper is a class or method a program can
see; `Network`'s are class methods and unguarded.

* **Modules.** `address` reads hosts, addresses and ports and shows addresses (IPv4 in the
  numbers-and-dots forms `inet_aton` takes, IPv6 with a numeric zone or an interface's name,
  IPv4-mapped shown as IPv4). `error` builds the 48.3 and 48.4 conditions and their five
  `ADDITIONAL` items from a `NetError`. `wait` reads timeout arguments and parks a native method.
  `lookup` is the lookup engine. `network` holds `Network`'s methods. `transport`, `stream`,
  `connect` and `server` are the stream sockets'.
* **Wait model.** A native method that has to wait calls `wait::park` with the descriptors to
  poll, a deadline, an `EndMark`, the one object to keep rooted (an `Array` for several), and a
  continuation, which is handed that object back; what else it holds holds no object. The
  activity parks unpinned through
  rxsock's helper (the reactor, or a pool thread on Windows) as rxsock's own waits do, the call
  answers `Entered`, and the continuation runs when the wait ends, with the `Ended` reasons:
  `halted`, `marked` (something ended the mark: an answered lookup, a close) and `timed_out`.
  A continuation may park again. A halt, by signal or by `Message~halt`, ends the wait at once;
  the continuation answers and the HALT is raised at the call's clause.
* **Lookups.** Each question (its kind, its subject and the test delay) has one entry in a
  process-wide table: a question asked while its lookup is under way, or within a second of the
  answer, gets that lookup. At most 64 are under way; the 65th is refused with 48.3 and
  `EAI_AGAIN`. Under way lookups queue for a pool of at most 16 resolver threads. A thread is
  started whenever the free ones are fewer than the queued lookups, so a lookup waits behind
  another's resolver call only once all 16 are busy; a thread ends when the queue is empty. A job
  starts once its test delay (`OOSOCKETS_TEST_LOOKUP_DELAY`, milliseconds, read from the
  interpreter's environment) has passed. Each resolver thread reserves a stack and an allocator
  arena of address space, so bounding the threads keeps lookups working under an address-space
  limit. A resolver call that panics answers its lookup with `EAI_FAIL`. A caller that gives up
  leaves its lookup to finish. `Network~lookupTimeout` is the interpreter's.
* **Errors.** `error::raise(layer, &NetError, Subject)` is the one way a 48.3 or 48.4 is raised:
  the subject renders the parenthesised hosts and port, the layer picks the code, and the TLS
  layer reports a socket failure's place as `TLS`. Words for errno and `EAI_*` codes are the
  package's own; a code without words of its own is `system failure` or `name lookup failed`
  with the system's text after a colon, and the system's text is also the fourth item.
* `interfaces` and `localAddresses` list interfaces through `getifaddrs`; on Windows they raise
  48.3.
* **Stream sockets.** `transport` is the seam a connection's bytes go through: `Transport` has
  one variant per kind of byte stream (`Plain` over the socket now), and every read, write,
  count of bytes that have arrived, shutdown, address and close of a `TCPSocket` goes through
  it, with the poll interest it needs for reading and for writing, so that a TLS session can
  replace a plain transport in place. `stream` keeps a `TCPSocket`'s state as the object's
  native state (`Rc<RefCell<Connection>>`, so that a copy of the object is the same socket):
  the transport (`None` once closed), the bytes read ahead, what `bufferOutput` keeps, the
  timeouts, the description, and a `Gate` for reads and one for writes. A gate lets one call
  at a time through; a call that finds it busy queues an `EndMark` and parks on it, and the call
  leaving ends the first mark whose waiter is still there. Each waiting call is a `Pending`
  (the job, the deadline, the bytes being sent) held across its parks and run again from the
  socket's state when it resumes. A read that has to wait first sends what was kept, holding the
  write gate while it does. `close` closes the descriptor through `rxsock::end_waits_on`, so
  every wait on it ends at once, and ends every gate's queue. `connect` makes the connections
  (several attempts at once, each a non-blocking socket polled in one wait together with the
  lookups' marks), and `server` the listening sockets. An `accept` keeps the server and the
  class of the socket it makes in an `Array` across its wait, since the class is found while
  the method's package is the running one.

## Rexx packages

* **`socket.cls`**: `Socket`, `InetAddress`, `HostInfo` over rxsock. Argument checks raise 93.914
  with the allowed values listed in a fixed order. `accept`, `recv`, `recvFrom` and `select` are
  unguarded, so a `send` or `close` from another activity runs while one waits; a `close` ends a
  waiting receive as the end of the stream. `select` leaves in each Array its own instances that
  are ready, in their order. `ioctl` answers FIONREAD's count, and 0 for any other command. A
  failed lookup leaves `HostInfo~address` null and the name as given.
* **`streamsocket.cls`**: `StreamSocket`, an `InputOutputStream` over a socket, made from a host
  and port or from a connected `Socket`; made from a `Socket` with no peer, `new` raises 97.1, as
  `.nil` does for `address`. A read or write on a stream not yet open opens it first;
  where that fails, `lineOut` answers 1, `charOut` the string's length and a read the null string,
  and nothing raises NOTREADY. A read opens before it checks its arguments. A write sends all of
  its string, a send after another; one that fails makes the stream NOTREADY with the socket's
  errno and raises NOTREADY (`say` raises nothing), one that succeeds makes it READY. A line ends
  at LF, a CR before it dropped; at the end of the connection what is left is the last line, then
  `lineIn` answers the null string and `charIn` what has come, and both raise NOTREADY. The
  condition's `ADDITIONAL` is an Array holding `Socket`. `close` answers `READY:` where it
  succeeds, also for a stream never opened (the book says a null string there; ooRexx answers
  `READY:`).
* **`logicalwrapper.cls`**: `LogicalWrapper`, whose instances hold the string `1` or `0` and
  forward every message without a method of their own to it. `activate` makes the two instances
  of each class, so a subclass has its own. `json.cls` and `yaml.cls` have their logical
  values as subclasses of it.
* **`json.cls`**: `JSON` over the `json-event-parser` crate, which was chosen because it keeps a
  number as the text writes it (`serde_json` turns `1E5` into `1e+5`), has no dependencies and no
  recursion. The native `JsonEvents` (`src/correxxt/src/builtin/json.rs`) answers the parts of a
  text as an Array of strings and `json.cls` builds the objects from it, so the classes of the
  objects stay in Rexx. The crate reads UTF-8 while a Rexx string is bytes, so each byte goes in
  as the character of its number, and an escape sequence of no single byte is kept from the crate
  by a second backslash. Writing and the XML form are Rexx.
* **`yaml.cls`**: `YAML` over the `yaml-rust2` crate, which was chosen because it reads all of the
  YAML test suite as the suite expects and gives access to its scanner. The native `YamlEvents`
  (`src/correxxt/src/builtin/yaml.rs`) runs the crate's parser over a text and answers its events
  as an Array of strings, and `yaml.cls` builds the objects. The parser resolves aliases and tags
  and passes over directives, while `yaml.cls` answers their names as the text has them, so the
  native takes those from the scanner's tokens. A byte that is no UTF-8 goes in as a private
  character. The crate knows only the last of several `%TAG` directives and counts the bytes of a
  block scalar as characters, so the native checks the handles and works out the positions itself.
  Writing and the XML form are Rexx.
* **`csvStream.cls`**: `csvStream`, all in Rexx. It reads the header through the stream itself, or
  through a second one where the stream is open only for writing, and remembers where it ends.
  `close` writes the file again when the header changed, as ooRexx's does.
* **`hostemu`**: the environment `HostEmu`, which a load of the library adds to the instance
  (`src/correxxt/src/builtin/hostemu.rs`). To `.CommandHandler` it is a `SUBCOM` handler, as
  ooRexx's is a classic one. Each file has one handle with a read buffer, so that a write after a
  read goes to the place of the next line. The open files belong to the instance.
* **`dateparser.cls`**: `DateParser`, `DateFormatter` and `DateFormats`, all in Rexx. One method
  walks a template and sends a message for each of its parts, and a private class for each
  direction answers these messages, so both directions read a template in the same way.
* **`checksum.cls`**: `Checksum` over the native `ChecksumCrc32`, which is the `crc32fast` crate
  (`src/correxxt/src/builtin/checksum.rs`). The native takes and answers a checksum as text, so an
  instance holds a string and `append` can compute the new value aside and keep the old one after
  an error. ooRexx needs a library `rxchecksum` for this, which correxxt does not have.
* **`rxftp.cls`**: `rxftp` over the functions of `rxsock`, all in Rexx. Every method runs in the
  activity of its caller, so a transfer ends before the reply to it is read. In active mode it waits
  for the server to connect and for a line on the control connection at once, because a server that
  can't connect says so there.
* **`mime.cls`**: `mimepart` and `mimemultipart` render MIME headers and bodies byte for byte; a
  content line `.` is stored as `..`; the multipart boundary is derived from the date and time.
* **`smtp.cls`**: `smtpmsg` and `smtp`. `localhost` is the local host's name as
  `SockGetHostName` answers it, and has no setter (Deviation 219; ooRexx's is the `HostInfo` of
  `127.0.0.1`). `connect` answers -1 without sending anything where the stream cannot be opened,
  sends `EHLO` with that name, logs in with `AUTH LOGIN` when offered, and `send` runs
  `MAIL FROM`, `RCPT TO`, `DATA` and the message, each step checking the reply's first digit.
  `response` is the text of the last reply after its code (Deviation 220).
