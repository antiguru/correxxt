//! The C function declarations, once in header order. The forwarding library
//! expands only its own signatures; the runtime expands the full header table.
//! Types of runtime-only entries are tokens, resolved only in that crate.

use std::ffi::{c_char, c_ushort, c_void};

use crate::layout::{
    CONSTRXSTRING, CSTRING, REXXPFN, RXSTRING, RexxLegacyQueueTime, RexxQueueTime, RexxReturnCode,
};

/// The declarations that the header generator and the export type checks share.
#[doc(hidden)]
#[macro_export]
macro_rules! export_declarations {
    ($define:ident) => {
        $define! {
            /// Runs a program in an interpreter of its own: the argument count and array, the program name,
            /// an in-store source and image pair or `NULL`, the initial command environment, the call type
            /// such as `RXCOMMAND`, the exits up to `RXENDLST`, the return code and the result. An empty
            /// environment string counts as none. An in-store pair with only its source gets the program's
            /// image back in its second string, in a block `RexxFreeMemory` releases; a pair whose two
            /// `strptr` are both `NULL` runs the macrospace macro of the program's name. Under `RXCOMMAND`,
            /// a single argument `//T`, compared without regard to case, translates the program without
            /// running it. The return code becomes the result as a whole number where a `short` holds it,
            /// else 0. It answers 0, or the negated major number of the error that ended the program, which
            /// the return code then holds too; under `//T` it leaves the return code as it was. A result
            /// that does not fit its buffer with a NUL comes in a block `RexxFreeMemory` releases. Where a
            /// run that ended without an error gives no result, the result's `strptr` becomes `NULL` and
            /// its length 0, even where the caller gave a buffer; after an error or under `//T` the
            /// caller's `RXSTRING` is left as it was.
            runtime RexxStart in "rexx.h" alias "REXXSTART" pointer PFNREXXSTART = extern "C" fn(
                usize,
                *mut CONSTRXSTRING,
                CSTRING,
                *mut RXSTRING,
                CSTRING,
                c_int,
                *mut RXSYSEXIT,
                *mut c_short,
                *mut RXSTRING,
            ) -> c_int;
            /// Does nothing and returns at once, without waiting for any program. It is kept so that
            /// programs that call it still link.
            runtime RexxWaitForTermination in "rexx.h" alias "REXXWAITFORTERMINATION"
                pointer PFNREXXWAITFORTERMINATION = extern "C" fn();
            /// Answers 1 at every call and does nothing else. It is kept so that programs that call
            /// it still link.
            runtime RexxDidRexxTerminate in "rexx.h" alias "REXXDIDREXXTERMINATE"
                pointer PFNREXXDIDREXXTERMINATE = extern "C" fn() -> RexxReturnCode;
            /// Does nothing and answers 1. The API service ends by itself once no process is
            /// connected to it and it holds no named queue, registration or macro.
            forwarded RexxShutDownAPI in "rexx.h" alias "REXXSHUTDOWNAPI"
                pointer PFNREXXSHUTDOWNAPI = extern "C" fn() -> RexxReturnCode;
            /// Translates the program file named first and, where the output file name is not `NULL`,
            /// writes its image to that file. The exit list is not used: a translation runs no exit.
            /// Answers 0, or the negated major number of the error, which is reported on standard
            /// error.
            runtime RexxTranslateProgram in "rexx.h" alias "REXXTRANSLATEPROGRAM"
                pointer PFNREXXTRANSLATEPROGRAM = extern "C" fn(CSTRING, CSTRING, *mut RXSYSEXIT) -> RexxReturnCode;
            /// Translates the source string under the program name given and stores its image in the
            /// result `RXSTRING`, in a block `RexxFreeMemory` releases. Answers 0, or the negated
            /// major number of the error, which is reported nowhere, leaving the result untouched.
            runtime RexxTranslateInstoreProgram in "rexx.h" alias "REXXTRANSLATEINSTOREPROGRAM"
                pointer PFNREXXTRANSLATEINSTOREPROGRAM = extern "C" fn(CSTRING, *mut CONSTRXSTRING, *mut RXSTRING) -> RexxReturnCode;
            /// Answers the version banner that `rexx -v` prints, without its line end, as a
            /// NUL-terminated string in a block `RexxFreeMemory` releases, or `NULL` where none can
            /// be allocated.
            runtime RexxGetVersionInformation in "rexx.h" alias "REXXGETVERSIONINFORMATON"
                pointer PFNGETVERSIONINFORMATION = extern "C" fn() -> *mut c_char;
            /// Registers a subcommand handler with the API service: the environment name, the
            /// library, the procedure in it, a two-pointer user area or `NULL`, and `RXSUBCOM_NONDROP`
            /// where only the registering process may drop it. Answers `RXSUBCOM_OK`, `RXSUBCOM_DUP`
            /// where the name is already registered for that library, `RXSUBCOM_BADENTRY` where the
            /// library or the procedure is `NULL`, and `RXSUBCOM_NOTINIT` where the service is
            /// unreachable.
            forwarded RexxRegisterSubcomDll in "rexx.h" alias "REXXREGISTERSUBCOMDLL"
                pointer PFNREXXREGISTERSUBCOMDLL = extern "C" fn(CSTRING, CSTRING, CSTRING, CSTRING, usize) -> RexxReturnCode;
            /// Registers a subcommand handler by its entry point, for this process only: the environment
            /// name, the handler and a two-pointer user area or `NULL`. Answers `RXSUBCOM_OK`,
            /// `RXSUBCOM_BADENTRY` where the handler is `NULL`, and `RXSUBCOM_DUP` where this process
            /// already registered one under the name, compared without regard to case, which stays.
            forwarded RexxRegisterSubcomExe in "rexx.h" alias "REXXREGISTERSUBCOMEXE"
                pointer PFNREXXREGISTERSUBCOMEXE = extern "C" fn(CSTRING, REXXPFN, CSTRING) -> RexxReturnCode;
            /// Answers `RXSUBCOM_OK` where a subcommand handler is registered under the name for the
            /// library given, setting the flag word to `RXSUBCOM_ISREG` and copying the two-pointer user
            /// area where not `NULL`; `RXSUBCOM_NOTREG` where none is, the flag word then 0;
            /// `RXSUBCOM_NOTINIT` where the service is unreachable. A `NULL` or empty library matches
            /// any, and `NULL` also looks at this process's handlers by address, first; an empty library
            /// does not.
            forwarded RexxQuerySubcom in "rexx.h" alias "REXXQUERYSUBCOM"
                pointer PFNREXXQUERYSUBCOM = extern "C" fn(CSTRING, CSTRING, *mut c_ushort, *mut c_char) -> RexxReturnCode;
            /// Drops a subcommand handler's registration by name and library. A `NULL` or empty library
            /// matches any, and `NULL` drops this process's handler by address first. Answers
            /// `RXSUBCOM_OK`, `RXSUBCOM_NOTREG` where none is found, `RXSUBCOM_NOCANDROP` where another
            /// process registered it as `RXSUBCOM_NONDROP`, and `RXSUBCOM_DUP` where a library is named and
            /// the registration stays, having been made more than once. With no library named, such a
            /// registration stays too, but the drop answers `RXSUBCOM_OK`.
            forwarded RexxDeregisterSubcom in "rexx.h" alias "REXXDEREGISTERSUBCOM"
                pointer PFNREXXDEREGISTERSUBCOM = extern "C" fn(CSTRING, CSTRING) -> RexxReturnCode;
            /// Serves each request of a chain of `SHVBLOCK`s against the variables of the program
            /// whose external function, subcommand handler or exit the calling thread runs, setting
            /// each block's return code, `RXSHV_BADF` for an unknown function code. Answers the
            /// blocks' codes OR'ed together, or `RXSHV_NOAVL` where the thread runs no such call.
            runtime RexxVariablePool in "rexx.h" alias "REXXVARIABLEPOOL"
                pointer PFNREXXVARIABLEPOOL = extern "C" fn(*mut SHVBLOCK) -> RexxReturnCode;
            /// Calls a label of the program whose external function the calling thread runs, as an internal
            /// function with the argument count and strings, storing the result and its leading integer as
            /// a `short`; a label that returns nothing sets the result's `strptr` to `NULL`. Answers
            /// `RX_CB_OK`; `RX_CB_BADN` for a missing label; `RX_CB_BADP` for a `NULL` label, or for a
            /// count above 0 with a `NULL` array; and `RX_CB_NOTSTARTED` where no such function runs. A
            /// condition or `EXIT` there ends the external function too: the call does not return.
            runtime RexxCallBack in "rexx.h" alias "REXXCALLBACK" pointer PFNREXXCALLBACK = extern "C-unwind" fn(
                CSTRING,
                usize,
                *mut CONSTRXSTRING,
                *mut c_short,
                *mut RXSTRING,
            ) -> RexxReturnCode;
            /// Registers an external function with the API service: the function name, the library and the
            /// procedure in it, looked up when the function is called. Only the registering process may
            /// drop it. Answers `RXFUNC_OK`, `RXFUNC_DEFINED` where the name is already registered for that
            /// library, 1001 (`RXSUBCOM_BADENTRY`) where the library or the procedure is `NULL`, and
            /// `RXFUNC_NOTINIT` where the service is unreachable. The same name registered with another
            /// library answers `RXFUNC_OK` and keeps both registrations; a call then uses the one most
            /// recently registered or looked up. See r[native.loading.classic-package].
            forwarded RexxRegisterFunctionDll in "rexx.h" alias "REXXREGISTERFUNCTIONDLL"
                pointer PFNREXXREGISTERFUNCTIONDLL = extern "C" fn(CSTRING, CSTRING, CSTRING) -> RexxReturnCode;
            /// Registers an external function by its entry point, for this process only, under the name
            /// given; a call finds it before any registration of the name with a library. Answers
            /// `RXFUNC_OK`, `RXFUNC_DEFINED` where this process already registered one under the name,
            /// compared without regard to case, which stays, and 1001 (`RXSUBCOM_BADENTRY`) where the entry
            /// point is `NULL`.
            forwarded RexxRegisterFunctionExe in "rexx.h" alias "REXXREGISTERFUNCTIONEXE"
                pointer PFNREXXREGISTERFUNCTIONEXE = extern "C" fn(CSTRING, REXXPFN) -> RexxReturnCode;
            /// Drops an external function's registration by name, compared without regard to case: this
            /// process's function by address first, else one registered with a library. A registration made
            /// more than once with a library stays after the first drop, which still answers `RXFUNC_OK`.
            /// Answers `RXFUNC_OK`, `RXFUNC_NOTREG` where none is found, 40 (`RXSUBCOM_NOCANDROP`, which
            /// rexxapidefs.h also names `RXFUNC_MODNOTFND`) where another process registered it, and
            /// `RXFUNC_NOTINIT` where the API service is needed and unreachable.
            forwarded RexxDeregisterFunction in "rexx.h" alias "REXXDEREGISTERFUNCTION"
                pointer PFNREXXDEREGISTERFUNCTION = extern "C" fn(CSTRING) -> RexxReturnCode;
            /// Answers `RXFUNC_OK` where an external function is registered under the name, compared
            /// without regard to case, by address in this process or with a library, `RXFUNC_NOTREG` where
            /// none is, and `RXFUNC_NOTINIT` where the API service is needed and unreachable.
            forwarded RexxQueryFunction in "rexx.h" alias "REXXQUERYFUNCTION"
                pointer PFNREXXQUERYFUNCTION = extern "C" fn(CSTRING) -> RexxReturnCode;
            /// Registers an exit handler with the API service, for a `RexxStart` exit list to name:
            /// the handler name, the library, the procedure in it, a two-pointer user area or `NULL`, and
            /// `RXEXIT_NONDROP` where only the registering process may drop it. Answers `RXEXIT_OK`,
            /// `RXEXIT_DUP` where the name is already registered for that library, `RXEXIT_BADENTRY`
            /// where the library or the procedure is `NULL`, and `RXEXIT_NOTINIT` where the service is
            /// unreachable.
            forwarded RexxRegisterExitDll in "rexx.h" alias "REXXREGISTEREXITDLL"
                pointer PFNREXXREGISTEREXITDLL = extern "C" fn(CSTRING, CSTRING, CSTRING, CSTRING, usize) -> RexxReturnCode;
            /// Registers an exit handler by its entry point, for this process only: the handler name, the
            /// handler and a two-pointer user area or `NULL`. Answers `RXEXIT_OK`, `RXEXIT_BADENTRY` where
            /// the handler is `NULL`, and `RXEXIT_DUP` where this process already registered one under the
            /// name, compared without regard to case, which stays.
            forwarded RexxRegisterExitExe in "rexx.h" alias "REXXREGISTEREXITEXE"
                pointer PFNREXXREGISTEREXITEXE = extern "C" fn(CSTRING, REXXPFN, CSTRING) -> RexxReturnCode;
            /// Drops an exit handler's registration by name and library. A `NULL` or empty library matches
            /// any, and `NULL` drops this process's handler by address first. Answers `RXEXIT_OK`,
            /// `RXEXIT_NOTREG` where none is found, `RXEXIT_NOCANDROP` where another process registered it
            /// as `RXEXIT_NONDROP`, and `RXEXIT_DUP` where a library is named and the registration stays,
            /// having been made more than once. With no library named, such a registration stays too, but
            /// the drop answers `RXEXIT_OK`.
            forwarded RexxDeregisterExit in "rexx.h" alias "REXXDEREGISTEREXIT"
                pointer PFNREXXDEREGISTEREXIT = extern "C" fn(CSTRING, CSTRING) -> RexxReturnCode;
            /// Answers `RXEXIT_OK` where an exit handler is registered under the name for the library
            /// given, setting the flag word to `RXEXIT_ISREG` and copying the two-pointer user area where
            /// not `NULL`; `RXEXIT_NOTREG` where none is, the flag word then 0; `RXEXIT_NOTINIT` where the
            /// service is unreachable. A `NULL` or empty library matches any, and `NULL` also looks at this
            /// process's handlers by address, first; an empty library does not.
            forwarded RexxQueryExit in "rexx.h" alias "REXXQUERYEXIT"
                pointer PFNREXXQUERYEXIT = extern "C" fn(CSTRING, CSTRING, *mut c_ushort, *mut c_char) -> RexxReturnCode;
            /// Asks the program that a `RexxStart` call on the thread runs to halt: every activity of its
            /// interpreter takes the HALT condition at its next clause. A thread inside a native call of an
            /// interpreter is reached the same way. The process id is ignored. Answers `RXARI_OK`, or
            /// `RXARI_NOT_FOUND` where nothing on the thread can be halted.
            runtime RexxSetHalt in "rexx.h" alias "REXXSETHALT"
                pointer PFNREXXSETHALT = extern "C" fn(process_id_t, thread_id_t) -> RexxReturnCode;
            /// Turns on the external trace of the program that a `RexxStart` call on the thread runs:
            /// from its next clause the code it is running traces as under `TRACE ?R`. The process id
            /// is ignored. Answers `RXARI_OK`, or `RXARI_NOT_FOUND` where no such call runs on the
            /// thread.
            runtime RexxSetTrace in "rexx.h" alias "REXXSETTRACE"
                pointer PFNREXXSETTRACE = extern "C" fn(process_id_t, thread_id_t) -> RexxReturnCode;
            /// Turns off the external trace of the program that a `RexxStart` call on the thread
            /// runs: from its next clause the code it is running runs untraced, as under `TRACE O`.
            /// The process id is ignored. Answers `RXARI_OK`, or `RXARI_NOT_FOUND` where no such call
            /// runs on the thread.
            runtime RexxResetTrace in "rexx.h" alias "REXXRESETTRACE"
                pointer PFNREXXRESETTRACE = extern "C" fn(process_id_t, thread_id_t) -> RexxReturnCode;
            /// Translates the program in the file and stores it in the macrospace under the name with the
            /// search position, replacing a macro of that name, the names compared without regard to case.
            /// Answers `RXMACRO_OK`, `RXMACRO_SOURCE_NOT_FOUND` where the file cannot be read or
            /// translated, and `RXMACRO_INVALID_POSITION` for any position but `RXMACRO_SEARCH_BEFORE` or
            /// `RXMACRO_SEARCH_AFTER`. It answers `RXMACRO_NOT_INIT` where the API service is unreachable.
            /// See r[native.header.deviation.185].
            forwarded RexxAddMacro in "rexx.h" alias "REXXADDMACRO"
                pointer PFNREXXADDMACRO = extern "C" fn(CSTRING, CSTRING, usize) -> RexxReturnCode;
            /// Removes the macro of the name, compared without regard to case, from the macrospace. Answers
            /// `RXMACRO_OK`, or `RXMACRO_NOT_FOUND` where the macrospace holds no macro of that name. It
            /// answers `RXMACRO_NOT_INIT` where the API service is unreachable.
            forwarded RexxDropMacro in "rexx.h" alias "REXXDROPMACRO"
                pointer PFNREXXDROPMACRO = extern "C" fn(CSTRING) -> RexxReturnCode;
            /// Writes to the file, in this interpreter's own format, the macros that the first count
            /// entries of the name list name, or every macro where the list is `NULL`. Answers
            /// `RXMACRO_OK`; `RXMACRO_NOT_FOUND` where a listed macro is absent; `RXMACRO_FILE_ERROR` where
            /// the file cannot be written or, with no list, the macrospace is empty; and
            /// `RXMACRO_NO_STORAGE` where the macros to write exceed the size a macrospace file can hold,
            /// as a list that names a macro many times can. It answers `RXMACRO_NOT_INIT` where the API
            /// service is unreachable.
            forwarded RexxSaveMacroSpace in "rexx.h" alias "REXXSAVEMACROSPACE"
                pointer PFNREXXSAVEMACROSPACE = extern "C" fn(usize, *mut CSTRING, CSTRING) -> RexxReturnCode;
            /// Adds to the macrospace the macros the file holds, replacing those of the same name: those
            /// that the first count entries of the name list name, or every one where the list is `NULL`; a
            /// listed name the file does not hold is skipped. Answers `RXMACRO_OK`, `RXMACRO_FILE_ERROR`
            /// where the file cannot be read or is cut short, the macros read before the cut staying
            /// loaded, and `RXMACRO_SIGNATURE_ERROR` where it lacks the layout that `RexxSaveMacroSpace`
            /// writes. It answers `RXMACRO_NOT_INIT` where the API service is unreachable. See
            /// r[native.header.deviation.185].
            forwarded RexxLoadMacroSpace in "rexx.h" alias "REXXLOADMACROSPACE"
                pointer PFNREXXLOADMACROSPACE = extern "C" fn(usize, *mut CSTRING, CSTRING) -> RexxReturnCode;
            /// Looks up the macro of the name, compared without regard to case. Answers `RXMACRO_OK` and
            /// writes its search position, `RXMACRO_SEARCH_BEFORE` or `RXMACRO_SEARCH_AFTER`, through the
            /// position pointer, or answers `RXMACRO_NOT_FOUND` and writes 0 where the macrospace holds
            /// none. It answers `RXMACRO_NOT_INIT` where the API service is unreachable. See
            /// r[native.header.deviation.185].
            forwarded RexxQueryMacro in "rexx.h" alias "REXXQUERYMACRO"
                pointer PFNREXXQUERYMACRO = extern "C" fn(CSTRING, *mut c_ushort) -> RexxReturnCode;
            /// Sets the search position of the macro of the name to `RXMACRO_SEARCH_BEFORE` or
            /// `RXMACRO_SEARCH_AFTER`. Answers `RXMACRO_OK`, `RXMACRO_NOT_FOUND` where there is no such
            /// macro, and `RXMACRO_INVALID_POSITION` for any other position, changing nothing whether or
            /// not the macro exists. It answers `RXMACRO_NOT_INIT` where the API service is unreachable.
            /// See r[native.header.deviation.185].
            forwarded RexxReorderMacro in "rexx.h" alias "REXXREORDERMACRO"
                pointer PFNREXXREORDERMACRO = extern "C" fn(CSTRING, usize) -> RexxReturnCode;
            /// Removes every macro from the macrospace, which all processes of the user share. Answers
            /// `RXMACRO_OK`. It answers `RXMACRO_NOT_INIT` where the API service is unreachable.
            forwarded RexxClearMacroSpace in "rexx.h" alias "REXXCLEARMACROSPACE"
                pointer PFNREXXCLEARMACROSPACE = extern "C" fn() -> RexxReturnCode;
            /// Creates a queue under the requested name, or a generated one where that is `NULL` or in use,
            /// writes its name into the buffer of the given size, and sets the flag to 1 where the
            /// requested name was in use, else 0. Answers `RXQUEUE_OK`, `RXQUEUE_BADQNAME` for an invalid
            /// name or `SESSION`, `RXQUEUE_NOTINIT` where the service is unreachable, and `RXQUEUE_STORAGE`
            /// where the requested name does not fit the buffer or a generated one was cut to fit. A
            /// generated name has at least 10 characters. Where it was cut, the queue is still made under
            /// the whole generated name, so the name in the buffer names nothing and the queue stays until
            /// something deletes it by its whole name.
            forwarded RexxCreateQueue in "rexx.h" pointer PFNREXXCREATEQUEUE
                = extern "C" fn(*mut c_char, usize, CSTRING, *mut usize) -> RexxReturnCode;
            /// Opens the queue of the name, creating it where it does not exist, and sets the flag to 1
            /// where it existed already and 0 where it was created. `NULL` or `SESSION`, compared without
            /// regard to case, names the session queue, which always exists, so the flag is 1. Answers
            /// `RXQUEUE_OK`, `RXQUEUE_BADQNAME` for an invalid name, and `RXQUEUE_NOTINIT` where the
            /// service is unreachable.
            forwarded RexxOpenQueue in "rexx.h" pointer PFNREXXOPENQUEUE
                = extern "C" fn(CSTRING, *mut usize) -> RexxReturnCode;
            /// Answers `RXQUEUE_OK` where a queue of the name, compared without regard to case, exists,
            /// `RXQUEUE_NOTREG` where none does, `RXQUEUE_BADQNAME` for an invalid name, and
            /// `RXQUEUE_NOTINIT` where the service is unreachable. `NULL` or `SESSION` names the session
            /// queue, for which it answers `RXQUEUE_OK`.
            forwarded RexxQueueExists in "rexx.h" pointer PFNREXXQUEUEEXISTS = extern "C" fn(CSTRING) -> RexxReturnCode;
            /// Deletes the queue of the name with the lines it holds. Answers `RXQUEUE_OK`,
            /// `RXQUEUE_NOTREG` where there is no such queue, `RXQUEUE_ACCESS` where a pull waits on it,
            /// `RXQUEUE_BADQNAME` for an invalid name or for `NULL` or `SESSION`, which name the session
            /// queue, and `RXQUEUE_NOTINIT` where the service is unreachable.
            forwarded RexxDeleteQueue in "rexx.h" pointer PFNREXXDELETEQUEUE = extern "C" fn(CSTRING) -> RexxReturnCode;
            /// Writes through the count pointer the number of lines the queue of the name holds, where
            /// `NULL` or `SESSION` names the session queue. Answers `RXQUEUE_OK`, `RXQUEUE_NOTREG` with a
            /// count of 0 where there is no such queue, `RXQUEUE_BADQNAME` for an invalid name, and
            /// `RXQUEUE_NOTINIT` where the service is unreachable.
            forwarded RexxQueryQueue in "rexx.h" pointer PFNREXXQUERYQUEUE
                = extern "C" fn(CSTRING, *mut usize) -> RexxReturnCode;
            /// Adds the bytes the `CONSTRXSTRING` holds as a line of the queue of the name, at its back for
            /// `RXQUEUE_FIFO` and at its front for `RXQUEUE_LIFO`. `NULL` or `SESSION` names the session
            /// queue. Answers `RXQUEUE_OK`, `RXQUEUE_PRIORITY` for any other flag, `RXQUEUE_NOTREG` where
            /// there is no such queue, `RXQUEUE_BADQNAME` for an invalid name, and `RXQUEUE_NOTINIT` where
            /// the service is unreachable.
            forwarded RexxAddQueue in "rexx.h" pointer PFNREXXADDQUEUE
                = extern "C" fn(CSTRING, *mut CONSTRXSTRING, usize) -> RexxReturnCode;
            /// Takes the first line of the queue of the name (`NULL` or `SESSION`: the session queue) into
            /// the `RXSTRING`'s buffer, with no NUL after it, where it is shorter than that, else into a
            /// new NUL-terminated block for `RexxFreeMemory`. It writes the local time the line was added,
            /// months from 0 and years from 1900, with `hundredths` and `microseconds` 0. A `NULL`
            /// `RXSTRING` pointer takes the line and discards it. Answers `RXQUEUE_OK`; `RXQUEUE_EMPTY` for
            /// an empty queue under `RXQUEUE_NOWAIT`, where `RXQUEUE_WAIT` waits instead;
            /// `RXQUEUE_BADWAITFLAG` for any other flag; `RXQUEUE_NOTREG` where there is no such queue;
            /// `RXQUEUE_BADQNAME` for an invalid name; `RXQUEUE_NOTINIT` where the service is unreachable;
            /// and `RXQUEUE_MEMFAIL` where no block can be allocated, the line then being lost.
            forwarded RexxPullFromQueue in "rexx.h" pointer PFNREXXPULLFROMQUEUE
                = extern "C" fn(CSTRING, *mut RXSTRING, *mut RexxQueueTime, usize) -> RexxReturnCode;
            /// Removes every line from the queue of the name, which stays in place; `NULL` or `SESSION`
            /// names the session queue. Answers `RXQUEUE_OK`, `RXQUEUE_NOTREG` where there is no such
            /// queue, `RXQUEUE_BADQNAME` for an invalid name, and `RXQUEUE_NOTINIT` where the service is
            /// unreachable.
            forwarded RexxClearQueue in "rexx.h" pointer PFNREXXCLEARQUEUE = extern "C" fn(CSTRING) -> RexxReturnCode;
            /// Takes the first line of a queue as `RexxPullFromQueue` does, and writes the time it was
            /// added in this platform's date and time type: on Unix a `REXXDATETIME` whose `valid` is 1 and
            /// whose `hundredths` and `microseconds` are 0, on Windows a `SYSTEMTIME` whose `wMilliseconds`
            /// is 0. A `REXXDATETIME` counts the month from 0 and the year from 1900, as
            /// `RexxPullFromQueue` does; a `SYSTEMTIME` counts the month from 1 and holds the whole year.
            forwarded RexxPullQueue in platform pointer PFNREXXPULLQUEUE
                = extern "C" fn(CSTRING, *mut RXSTRING, *mut RexxLegacyQueueTime, usize) -> RexxReturnCode;
            /// Allocates a block of the given number of bytes with the C library's `malloc`, so that
            /// `RexxFreeMemory` or `free` releases it. Answers `NULL` where the block cannot be
            /// allocated.
            forwarded RexxAllocateMemory in "rexx.h" pointer PFNREXXALLOCATEMEMORY
                = extern "C" fn(usize) -> *mut c_void;
            /// Releases a block that `RexxAllocateMemory` answered, or that the API allocated for the
            /// caller, such as a pulled queue line too long for the caller's buffer. A `NULL` block
            /// is allowed. Answers 0.
            forwarded RexxFreeMemory in "rexx.h" pointer PFNREXXFREEMEMORY
                = extern "C" fn(*mut c_void) -> RexxReturnCode;
            /// Creates an interpreter instance and attaches the calling thread to it, writing the
            /// instance and the thread's context through the first two pointers where they are not
            /// `NULL`. The option list, which may be `NULL`, ends at an entry whose name is `NULL`,
            /// and an entry of an unknown name ends it too. Answers 1 on success and 0 where the
            /// interpreter did not start.
            runtime RexxCreateInterpreter in "oorexxapi.h" = extern "C" fn(
                *mut *mut RexxInstance_,
                *mut *mut RexxThreadContext_,
                *mut RexxOption,
            ) -> RexxReturnCode;
            /// Translates a program file into an image file, encoded or not.
            runtime RexxCompileProgram in undeclared = extern "C" fn(CSTRING, CSTRING, *mut RXSYSEXIT, bool) -> RexxReturnCode;
            /// Writes the interpreter's image to a file.
            runtime RexxCreateInterpreterImage in undeclared = extern "C" fn(CSTRING);
            /// The text of an error message, by its code.
            runtime RexxGetErrorMessage in undeclared = extern "C" fn(c_int) -> CSTRING;
            /// The text of an error message, by its number.
            runtime RexxGetErrorMessageByNumber in undeclared = extern "C" fn(c_int) -> CSTRING;
            /// Sorts the elements of a stem.
            runtime RexxStemSort in undeclared = extern "C" fn(
                RexxStemObject,
                CSTRING,
                c_int,
                c_int,
                isize,
                isize,
                isize,
                isize,
            ) -> RexxReturnCode;
            /// Loads a subcommand handler's library.
            forwarded RexxLoadSubcom in undeclared = extern "C" fn(CSTRING, CSTRING) -> RexxReturnCode;
            /// Creates the session queue of this process.
            forwarded RexxCreateSessionQueue in undeclared = extern "C" fn() -> RexxReturnCode;
            /// Deletes the session queue of this process.
            forwarded RexxDeleteSessionQueue in undeclared = extern "C" fn() -> RexxReturnCode;
        }
    };
}

macro_rules! forwarding_signatures {
    ($(
        $(#[doc = $doc:literal])+
        $kind:ident $name:ident in $where:tt $(alias $alias:literal)? $(pointer $pointer:ident)?
            = extern $abi:literal fn($($arg:ty),* $(,)?) $(-> $ret:ty)?;
    )*) => {
        /// The classic functions exported by the forwarding library.
        pub mod signatures {
            use super::*;
            $(forwarding_signatures!(@one $kind $(#[doc = $doc])+ $name
                = extern $abi fn($($arg),*) $(-> $ret)?);)*
        }
    };
    (@one forwarded $(#[doc = $doc:literal])+ $name:ident
        = extern $abi:literal fn($($arg:ty),*) $(-> $ret:ty)?) => {
        $(#[doc = $doc])+ pub type $name = unsafe extern $abi fn($($arg),*) $(-> $ret)?;
    };
    (@one runtime $($other:tt)*) => {};
}

export_declarations!(forwarding_signatures);
