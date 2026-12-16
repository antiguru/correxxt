/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/*
 * The classic Rexx programming interface: the scalar and object handle types,
 * the string, exit and shared-variable structures, the queue time stamp, the
 * system exit parameter blocks, the handler types, and the functions the
 * interpreter and the API libraries export.
 *
 * Each section between a BEGIN GENERATED and an END GENERATED line is written
 * from correxxt's Rust definitions by src/api/src/header.rs:
 * change those, then run the headers_are_current test of correxxt-api with
 * REXX_HEADERS_REFRESH=1. The rest of this file is written by hand.
 */

#ifndef CORREXXT_REXX_H
#define CORREXXT_REXX_H

#include "rexxapitypes.h"
#include "rexxplatformdefs.h"
#include "rexxapidefs.h"

#ifdef __cplusplus
extern "C" {
#endif

/* The calling convention of a function the interpreter calls. */
#define RexxEntry REXXENTRY

/* BEGIN GENERATED typedefs */
typedef ssize_t wholenumber_t;
typedef size_t stringsize_t;
typedef size_t logical_t;
typedef const char *CSTRING;
typedef void *POINTER;
typedef int RexxReturnCode;
/* END GENERATED typedefs */

/* The parameter block an exit handler receives; its layout is the one the
 * exit's function code names. */
typedef char *PEXIT;

/* BEGIN GENERATED handles */
#ifdef __cplusplus
}
struct _RexxObjectPtr {};
struct _RexxStringObject : public _RexxObjectPtr {};
struct _RexxBufferStringObject : public _RexxStringObject {};
struct _RexxArrayObject : public _RexxObjectPtr {};
struct _RexxBufferObject : public _RexxObjectPtr {};
struct _RexxPointerObject : public _RexxObjectPtr {};
struct _RexxMethodObject : public _RexxObjectPtr {};
struct _RexxRoutineObject : public _RexxObjectPtr {};
struct _RexxPackageObject : public _RexxObjectPtr {};
struct _RexxClassObject : public _RexxObjectPtr {};
struct _RexxDirectoryObject : public _RexxObjectPtr {};
struct _RexxStringTableObject : public _RexxObjectPtr {};
struct _RexxSupplierObject : public _RexxObjectPtr {};
struct _RexxStemObject : public _RexxObjectPtr {};
struct _RexxMutableBufferObject : public _RexxObjectPtr {};
struct _RexxVariableReferenceObject : public _RexxObjectPtr {};
typedef _RexxObjectPtr *RexxObjectPtr;
typedef _RexxStringObject *RexxStringObject;
typedef _RexxBufferStringObject *RexxBufferStringObject;
typedef _RexxArrayObject *RexxArrayObject;
typedef _RexxBufferObject *RexxBufferObject;
typedef _RexxPointerObject *RexxPointerObject;
typedef _RexxMethodObject *RexxMethodObject;
typedef _RexxRoutineObject *RexxRoutineObject;
typedef _RexxPackageObject *RexxPackageObject;
typedef _RexxClassObject *RexxClassObject;
typedef _RexxDirectoryObject *RexxDirectoryObject;
typedef _RexxStringTableObject *RexxStringTableObject;
typedef _RexxSupplierObject *RexxSupplierObject;
typedef _RexxStemObject *RexxStemObject;
typedef _RexxMutableBufferObject *RexxMutableBufferObject;
typedef _RexxVariableReferenceObject *RexxVariableReferenceObject;
extern "C" {
#else
typedef struct _RexxObjectPtr *RexxObjectPtr;
typedef struct _RexxStringObject *RexxStringObject;
typedef struct _RexxBufferStringObject *RexxBufferStringObject;
typedef struct _RexxArrayObject *RexxArrayObject;
typedef struct _RexxBufferObject *RexxBufferObject;
typedef struct _RexxPointerObject *RexxPointerObject;
typedef struct _RexxMethodObject *RexxMethodObject;
typedef struct _RexxRoutineObject *RexxRoutineObject;
typedef struct _RexxPackageObject *RexxPackageObject;
typedef struct _RexxClassObject *RexxClassObject;
typedef struct _RexxDirectoryObject *RexxDirectoryObject;
typedef struct _RexxStringTableObject *RexxStringTableObject;
typedef struct _RexxSupplierObject *RexxSupplierObject;
typedef struct _RexxStemObject *RexxStemObject;
typedef struct _RexxMutableBufferObject *RexxMutableBufferObject;
typedef struct _RexxVariableReferenceObject *RexxVariableReferenceObject;
#endif
/* END GENERATED handles */

/* BEGIN GENERATED structs */
typedef struct _RXSTRING RXSTRING;
typedef struct _CONSTRXSTRING CONSTRXSTRING;
typedef struct _RXSYSEXIT RXSYSEXIT;
typedef struct _SHVBLOCK SHVBLOCK;
typedef struct _RexxQueueTime RexxQueueTime;
typedef struct _RexxConditionData RexxConditionData;

/**
 * A counted byte string with a writable buffer. See r[native.header.rxstring].
 */
struct _RXSTRING {
    size_t strlength;
    char *strptr;
};

/**
 * A counted byte string with a read-only buffer. See r[native.header.rxstring].
 */
struct _CONSTRXSTRING {
    size_t strlength;
    const char *strptr;
};

/**
 * A classic system exit registration name and the exit code it serves.
 */
struct _RXSYSEXIT {
    const char *sysexit_name;
    int sysexit_code;
};

/**
 * One variable-pool operation, with a link to the next request.
 */
struct _SHVBLOCK {
    SHVBLOCK *shvnext;
    CONSTRXSTRING shvname;
    RXSTRING shvvalue;
    size_t shvnamelen;
    size_t shvvaluelen;
    unsigned char shvcode;
    unsigned char shvret;
};

/**
 * The timestamp returned by the extended queue pull. See r[native.header.queue-time].
 */
struct _RexxQueueTime {
    uint16_t hours;
    uint16_t minutes;
    uint16_t seconds;
    uint16_t hundredths;
    uint16_t day;
    uint16_t month;
    uint16_t year;
    uint16_t weekday;
    uint32_t microseconds;
    uint32_t yearday;
};

/**
 * `RexxConditionData`: a condition's code, return code, message, error
 * text, line and program, with the texts as strings. No function of the
 * interface takes or fills one. See r[native.calls.condition-data].
 */
struct _RexxConditionData {
    wholenumber_t code;
    wholenumber_t rc;
    RXSTRING message;
    RXSTRING errortext;
    size_t position;
    RXSTRING program;
};

typedef struct _RXFNC_FLAGS {
    unsigned rxfferr : 1;
    unsigned rxffnfnd : 1;
    unsigned rxffsub : 1;
} RXFNC_FLAGS;
typedef struct _RXOFNC_FLAGS {
    unsigned rxfferr : 1;
    unsigned rxffnfnd : 1;
    unsigned rxffsub : 1;
} RXOFNC_FLAGS;
typedef struct _RXEXF_FLAGS {
    unsigned rxfferr : 1;
    unsigned rxffnfnd : 1;
    unsigned rxffsub : 1;
} RXEXF_FLAGS;
typedef struct _RXCMD_FLAGS {
    unsigned rxfcfail : 1;
    unsigned rxfcerr : 1;
} RXCMD_FLAGS;
typedef struct _RXMSQ_FLAGS {
    unsigned rxfmlifo : 1;
} RXMSQ_FLAGS;
typedef struct _RXHLT_FLAGS {
    unsigned rxfhhalt : 1;
} RXHLT_FLAGS;
typedef struct _RXTRC_FLAGS {
    unsigned rxftrace : 1;
} RXTRC_FLAGS;

typedef struct _RXFNCCAL_PARM RXFNCCAL_PARM;
typedef struct _RXOFNCCAL_PARM RXOFNCCAL_PARM;
typedef struct _RXEXFCAL_PARM RXEXFCAL_PARM;
typedef struct _RXCMDHST_PARM RXCMDHST_PARM;
typedef struct _RXMSQPSH_PARM RXMSQPSH_PARM;
typedef struct _RXSIOSAY_PARM RXSIOSAY_PARM;
typedef struct _RXSIOTRC_PARM RXSIOTRC_PARM;
typedef struct _RXVARNOVALUE_PARM RXVARNOVALUE_PARM;
typedef struct _RXVALCALL_PARM RXVALCALL_PARM;
typedef struct _RXMSQPLL_PARM RXMSQPLL_PARM;
typedef struct _RXMSQSIZ_PARM RXMSQSIZ_PARM;
typedef struct _RXMSQNAM_PARM RXMSQNAM_PARM;
typedef struct _RXSIOTRD_PARM RXSIOTRD_PARM;
typedef struct _RXSIODTR_PARM RXSIODTR_PARM;
typedef struct _RXHLTTST_PARM RXHLTTST_PARM;
typedef struct _RXTRCTST_PARM RXTRCTST_PARM;

/**
 * The function name, arguments, and return buffer of a classic function exit.
 */
struct _RXFNCCAL_PARM {
    RXFNC_FLAGS rxfnc_flags;
    const char *rxfnc_name;
    unsigned short rxfnc_namel;
    const char *rxfnc_que;
    unsigned short rxfnc_quel;
    unsigned short rxfnc_argc;
    CONSTRXSTRING *rxfnc_argv;
    RXSTRING rxfnc_retc;
};

/**
 * The function name, argument objects, and result object of an object function exit.
 */
struct _RXOFNCCAL_PARM {
    RXOFNC_FLAGS rxfnc_flags;
    CONSTRXSTRING rxfnc_name;
    size_t rxfnc_argc;
    RexxObjectPtr *rxfnc_argv;
    RexxObjectPtr rxfnc_retc;
};

/**
 * The function name, argument objects, and result object of an object function exit.
 */
struct _RXEXFCAL_PARM {
    RXEXF_FLAGS rxfnc_flags;
    CONSTRXSTRING rxfnc_name;
    size_t rxfnc_argc;
    RexxObjectPtr *rxfnc_argv;
    RexxObjectPtr rxfnc_retc;
};

/**
 * The command environment, command text, and result of a command exit.
 */
struct _RXCMDHST_PARM {
    RXCMD_FLAGS rxcmd_flags;
    const char *rxcmd_address;
    unsigned short rxcmd_addressl;
    const char *rxcmd_dll;
    unsigned short rxcmd_dll_len;
    CONSTRXSTRING rxcmd_command;
    RXSTRING rxcmd_retc;
};

/**
 * The line and insertion mode of a queue push exit.
 */
struct _RXMSQPSH_PARM {
    RXMSQ_FLAGS rxmsq_flags;
    CONSTRXSTRING rxmsq_value;
};

/**
 * The text passed to a SAY or trace output exit.
 */
struct _RXSIOSAY_PARM {
    CONSTRXSTRING rxsio_string;
};

/**
 * The text passed to a SAY or trace output exit.
 */
struct _RXSIOTRC_PARM {
    CONSTRXSTRING rxsio_string;
};

/**
 * The variable name and replacement value of a NOVALUE exit.
 */
struct _RXVARNOVALUE_PARM {
    RexxStringObject variable_name;
    RexxObjectPtr value;
};

/**
 * The selector, variable name, and value of a VALUE exit.
 */
struct _RXVALCALL_PARM {
    RexxStringObject selector;
    RexxStringObject variable_name;
    RexxObjectPtr value;
};

/**
 * `RXMSQPLL_PARM`: the line a queue exit pulls.
 */
struct _RXMSQPLL_PARM {
    RXSTRING rxmsq_retc;
};

/**
 * `RXMSQSIZ_PARM`: the number of lines a queue exit reports.
 */
struct _RXMSQSIZ_PARM {
    size_t rxmsq_size;
};

/**
 * `RXMSQNAM_PARM`: the queue name a queue exit sets.
 */
struct _RXMSQNAM_PARM {
    RXSTRING rxmsq_name;
};

/**
 * `RXSIOTRD_PARM`: the line a terminal read exit answers.
 */
struct _RXSIOTRD_PARM {
    RXSTRING rxsiotrd_retc;
};

/**
 * `RXSIODTR_PARM`: the line a debug read exit answers.
 */
struct _RXSIODTR_PARM {
    RXSTRING rxsiodtr_retc;
};

/**
 * `RXHLTTST_PARM`: the flag a halt test exit sets.
 */
struct _RXHLTTST_PARM {
    RXHLT_FLAGS rxhlt_flags;
};

/**
 * `RXTRCTST_PARM`: the flag a trace test exit sets.
 */
struct _RXTRCTST_PARM {
    RXTRC_FLAGS rxtrc_flags;
};
/* END GENERATED structs */

/* BEGIN GENERATED pointers */
typedef RXSTRING *PRXSTRING;
typedef CONSTRXSTRING *PCONSTRXSTRING;
typedef RXSYSEXIT *PRXSYSEXIT;
typedef SHVBLOCK *PSHVBLOCK;
/* END GENERATED pointers */

/* In C++, BEGIN_EXTERN_C() opens a block of declarations with C linkage and
 * END_EXTERN_C() closes it; in C both expand to nothing. */
#ifdef __cplusplus
#define BEGIN_EXTERN_C() extern "C" {
#define END_EXTERN_C() }
#else
#define BEGIN_EXTERN_C()
#define END_EXTERN_C()
#endif

/* The null object reference, the null string pointer, and two older names of
 * the constant string types. */
#define NULLOBJECT NULL
#define NO_CSTRING NULL
#define CONSTANT_STRING CSTRING
#define CONSTANT_RXSTRING CONSTRXSTRING

/* MAKERXSTRING(r, p, l) points the RXSTRING r at the l characters at p.
 * RXSTRPTR(r) is its pointer and RXSTRLEN(r) its length, 0 when it is
 * empty. An RXSTRING is empty (RXNULLSTRING) when its pointer is null, the
 * null string (RXZEROLENSTRING) when its pointer is not null and its length
 * is 0, and valid (RXVALIDSTRING) when it holds at least one character. */
#define MAKERXSTRING(r, p, l) ((r).strptr = (p), (r).strlength = (l))
#define RXSTRPTR(r) ((r).strptr)
#define RXNULLSTRING(r) ((r).strptr == NULL)
#define RXZEROLENSTRING(r) ((r).strptr != NULL && (r).strlength == 0)
#define RXVALIDSTRING(r) ((r).strptr != NULL && (r).strlength != 0)
#define RXSTRLEN(r) (RXNULLSTRING(r) ? (size_t)0 : (size_t)(r).strlength)

/* BEGIN GENERATED handlers */
typedef RexxReturnCode REXXENTRY RexxSubcomHandler(CONSTRXSTRING *, unsigned short *, RXSTRING *);
typedef size_t REXXENTRY RexxRoutineHandler(CSTRING, size_t, CONSTRXSTRING *, CSTRING, RXSTRING *);
typedef size_t REXXENTRY RexxFunctionHandler(CSTRING, size_t, CONSTRXSTRING *, CSTRING, RXSTRING *);
typedef int REXXENTRY RexxExitHandler(int, int, PEXIT);
/* END GENERATED handlers */

/* BEGIN GENERATED constants */
/**
 * The longest queue name, in bytes. See r[native.header.classic-queues].
 */
#define MAX_QUEUE_NAME_LENGTH 250
/**
 * The return codes of `RexxCallBack`, which never answers `RX_CB_TOOMANYP`.
 */
#define RX_CB_OK 0
#define RX_CB_BADP 1
#define RX_CB_NOTSTARTED 2
#define RX_CB_TOOMANYP 3
#define RX_CB_BADN 8
/* END GENERATED constants */

/* BEGIN GENERATED exports */
/**
 * Runs a program in an interpreter of its own: the argument count and array, the program name,
 * an in-store source and image pair or `NULL`, the initial command environment, the call type
 * such as `RXCOMMAND`, the exits up to `RXENDLST`, the return code and the result. An empty
 * environment string counts as none. An in-store pair with only its source gets the program's
 * image back in its second string, in a block `RexxFreeMemory` releases; a pair whose two
 * `strptr` are both `NULL` runs the macrospace macro of the program's name. Under `RXCOMMAND`,
 * a single argument `//T`, compared without regard to case, translates the program without
 * running it. The return code becomes the result as a whole number where a `short` holds it,
 * else 0. It answers 0, or the negated major number of the error that ended the program, which
 * the return code then holds too; under `//T` it leaves the return code as it was. A result
 * that does not fit its buffer with a NUL comes in a block `RexxFreeMemory` releases. Where a
 * run that ended without an error gives no result, the result's `strptr` becomes `NULL` and
 * its length 0, even where the caller gave a buffer; after an error or under `//T` the
 * caller's `RXSTRING` is left as it was.
 */
int REXXENTRY RexxStart(size_t, CONSTRXSTRING *, CSTRING, RXSTRING *, CSTRING, int, RXSYSEXIT *, short *, RXSTRING *);
/**
 * Does nothing and returns at once, without waiting for any program. It is kept so that
 * programs that call it still link.
 */
void REXXENTRY RexxWaitForTermination(void);
/**
 * Answers 1 at every call and does nothing else. It is kept so that programs that call
 * it still link.
 */
RexxReturnCode REXXENTRY RexxDidRexxTerminate(void);
/**
 * Does nothing and answers 1. The API service ends by itself once no process is
 * connected to it and it holds no named queue, registration or macro.
 */
RexxReturnCode REXXENTRY RexxShutDownAPI(void);
/**
 * Translates the program file named first and, where the output file name is not `NULL`,
 * writes its image to that file. The exit list is not used: a translation runs no exit.
 * Answers 0, or the negated major number of the error, which is reported on standard
 * error.
 */
RexxReturnCode REXXENTRY RexxTranslateProgram(CSTRING, CSTRING, RXSYSEXIT *);
/**
 * Translates the source string under the program name given and stores its image in the
 * result `RXSTRING`, in a block `RexxFreeMemory` releases. Answers 0, or the negated
 * major number of the error, which is reported nowhere, leaving the result untouched.
 */
RexxReturnCode REXXENTRY RexxTranslateInstoreProgram(CSTRING, CONSTRXSTRING *, RXSTRING *);
/**
 * Answers the version banner that `rexx -v` prints, without its line end, as a
 * NUL-terminated string in a block `RexxFreeMemory` releases, or `NULL` where none can
 * be allocated.
 */
char *REXXENTRY RexxGetVersionInformation(void);
/**
 * Registers a subcommand handler with the API service: the environment name, the
 * library, the procedure in it, a 16-byte user area or `NULL`, and `RXSUBCOM_NONDROP`
 * where only the registering process may drop it. Answers `RXSUBCOM_OK`, `RXSUBCOM_DUP`
 * where the name is already registered for that library, and `RXSUBCOM_NOTINIT` where
 * the service is unreachable.
 */
RexxReturnCode REXXENTRY RexxRegisterSubcomDll(CSTRING, CSTRING, CSTRING, CSTRING, size_t);
/**
 * Registers a subcommand handler by its entry point, for this process only: the environment
 * name, the handler and a 16-byte user area or `NULL`. Answers `RXSUBCOM_OK`,
 * `RXSUBCOM_BADENTRY` where the handler is `NULL`, and `RXSUBCOM_DUP` where this process
 * already registered one under the name, compared without regard to case, which stays.
 */
RexxReturnCode REXXENTRY RexxRegisterSubcomExe(CSTRING, REXXPFN, CSTRING);
/**
 * Answers `RXSUBCOM_OK` where a subcommand handler is registered under the name for the
 * library given, setting the flag word to `RXSUBCOM_ISREG` and copying the 16-byte user area
 * where not `NULL`; `RXSUBCOM_NOTREG` where none is, the flag word then 0; `RXSUBCOM_NOTINIT`
 * where the service is unreachable. A `NULL` or empty library matches any, and `NULL` also
 * looks at this process's handlers by address, first; an empty library does not.
 */
RexxReturnCode REXXENTRY RexxQuerySubcom(CSTRING, CSTRING, unsigned short *, char *);
/**
 * Drops a subcommand handler's registration by name and library. A `NULL` or empty library
 * matches any, and `NULL` drops this process's handler by address first. Answers
 * `RXSUBCOM_OK`, `RXSUBCOM_NOTREG` where none is found, `RXSUBCOM_NOCANDROP` where another
 * process registered it as `RXSUBCOM_NONDROP`, and `RXSUBCOM_DUP` where a library is named and
 * the registration stays, having been made more than once. With no library named, such a
 * registration stays too, but the drop answers `RXSUBCOM_OK`.
 */
RexxReturnCode REXXENTRY RexxDeregisterSubcom(CSTRING, CSTRING);
/**
 * Serves each request of a chain of `SHVBLOCK`s against the variables of the program
 * whose external function, subcommand handler or exit the calling thread runs, setting
 * each block's return code, `RXSHV_BADF` for an unknown function code. Answers the
 * blocks' codes OR'ed together, or `RXSHV_NOAVL` where the thread runs no such call.
 */
RexxReturnCode REXXENTRY RexxVariablePool(SHVBLOCK *);
/**
 * Calls a label of the program whose external function the calling thread runs, as an internal
 * function with the argument count and strings, storing the result and its leading integer as
 * a `short`; a label that returns nothing sets the result's `strptr` to `NULL`. Answers
 * `RX_CB_OK`; `RX_CB_BADN` for a missing label; `RX_CB_BADP` for a `NULL` label, or for a
 * count above 0 with a `NULL` array; and `RX_CB_NOTSTARTED` where no such function runs. A
 * condition or `EXIT` there ends the external function too: the call does not return.
 */
RexxReturnCode REXXENTRY RexxCallBack(CSTRING, size_t, CONSTRXSTRING *, short *, RXSTRING *);
/**
 * Registers an external function with the API service: the function name, the library and the
 * procedure in it, looked up when the function is called. Only the registering process may
 * drop it. Answers `RXFUNC_OK`, `RXFUNC_DEFINED` where the name is already registered for that
 * library, and `RXFUNC_NOTINIT` where the service is unreachable. The same name registered
 * with another library answers `RXFUNC_OK` and keeps both registrations; a call then uses the
 * one most recently registered or looked up. See r[native.loading.classic-package].
 */
RexxReturnCode REXXENTRY RexxRegisterFunctionDll(CSTRING, CSTRING, CSTRING);
/**
 * Registers an external function by its entry point, for this process only, under the name
 * given; a call finds it before any registration of the name with a library. Answers
 * `RXFUNC_OK`, `RXFUNC_DEFINED` where this process already registered one under the name,
 * compared without regard to case, which stays, and 1001 (`RXSUBCOM_BADENTRY`) where the entry
 * point is `NULL`.
 */
RexxReturnCode REXXENTRY RexxRegisterFunctionExe(CSTRING, REXXPFN);
/**
 * Drops an external function's registration by name, compared without regard to case: this
 * process's function by address first, else one registered with a library. A registration made
 * more than once with a library stays after the first drop, which still answers `RXFUNC_OK`.
 * Answers `RXFUNC_OK`, `RXFUNC_NOTREG` where none is found, 40 (`RXSUBCOM_NOCANDROP`, which
 * rexxapidefs.h also names `RXFUNC_MODNOTFND`) where another process registered it, and
 * `RXFUNC_NOTINIT` where the API service is needed and unreachable.
 */
RexxReturnCode REXXENTRY RexxDeregisterFunction(CSTRING);
/**
 * Answers `RXFUNC_OK` where an external function is registered under the name, compared
 * without regard to case, by address in this process or with a library, `RXFUNC_NOTREG` where
 * none is, and `RXFUNC_NOTINIT` where the API service is needed and unreachable.
 */
RexxReturnCode REXXENTRY RexxQueryFunction(CSTRING);
/**
 * Registers an exit handler with the API service, for a `RexxStart` exit list to name:
 * the handler name, the library, the procedure in it, a 16-byte user area or `NULL`, and
 * `RXEXIT_NONDROP` where only the registering process may drop it. Answers `RXEXIT_OK`,
 * `RXEXIT_DUP` where the name is already registered for that library, and
 * `RXEXIT_NOTINIT` where the service is unreachable.
 */
RexxReturnCode REXXENTRY RexxRegisterExitDll(CSTRING, CSTRING, CSTRING, CSTRING, size_t);
/**
 * Registers an exit handler by its entry point, for this process only: the handler name, the
 * handler and a 16-byte user area or `NULL`. Answers `RXEXIT_OK`, `RXEXIT_BADENTRY` where the
 * handler is `NULL`, and `RXEXIT_DUP` where this process already registered one under the
 * name, compared without regard to case, which stays.
 */
RexxReturnCode REXXENTRY RexxRegisterExitExe(CSTRING, REXXPFN, CSTRING);
/**
 * Drops an exit handler's registration by name and library. A `NULL` or empty library matches
 * any, and `NULL` drops this process's handler by address first. Answers `RXEXIT_OK`,
 * `RXEXIT_NOTREG` where none is found, `RXEXIT_NOCANDROP` where another process registered it
 * as `RXEXIT_NONDROP`, and `RXEXIT_DUP` where a library is named and the registration stays,
 * having been made more than once. With no library named, such a registration stays too, but
 * the drop answers `RXEXIT_OK`.
 */
RexxReturnCode REXXENTRY RexxDeregisterExit(CSTRING, CSTRING);
/**
 * Answers `RXEXIT_OK` where an exit handler is registered under the name for the library
 * given, setting the flag word to `RXEXIT_ISREG` and copying the 16-byte user area where not
 * `NULL`; `RXEXIT_NOTREG` where none is, the flag word then 0; `RXEXIT_NOTINIT` where the
 * service is unreachable. A `NULL` or empty library matches any, and `NULL` also looks at this
 * process's handlers by address, first; an empty library does not.
 */
RexxReturnCode REXXENTRY RexxQueryExit(CSTRING, CSTRING, unsigned short *, char *);
/**
 * Asks the program that a `RexxStart` call on the thread runs to halt: every activity of its
 * interpreter takes the HALT condition at its next clause. A thread inside a native call of an
 * interpreter is reached the same way. The process id is ignored. Answers `RXARI_OK`, or
 * `RXARI_NOT_FOUND` where nothing on the thread can be halted.
 */
RexxReturnCode REXXENTRY RexxSetHalt(process_id_t, thread_id_t);
/**
 * Turns on the external trace of the program that a `RexxStart` call on the thread runs:
 * from its next clause the code it is running traces as under `TRACE ?R`. The process id
 * is ignored. Answers `RXARI_OK`, or `RXARI_NOT_FOUND` where no such call runs on the
 * thread.
 */
RexxReturnCode REXXENTRY RexxSetTrace(process_id_t, thread_id_t);
/**
 * Turns off the external trace of the program that a `RexxStart` call on the thread
 * runs: from its next clause the code it is running runs untraced, as under `TRACE O`.
 * The process id is ignored. Answers `RXARI_OK`, or `RXARI_NOT_FOUND` where no such call
 * runs on the thread.
 */
RexxReturnCode REXXENTRY RexxResetTrace(process_id_t, thread_id_t);
/**
 * Translates the program in the file and stores it in the macrospace under the name with the
 * search position, replacing a macro of that name, the names compared without regard to case.
 * Answers `RXMACRO_OK`, `RXMACRO_SOURCE_NOT_FOUND` where the file cannot be read or
 * translated, and `RXMACRO_INVALID_POSITION` for any position but `RXMACRO_SEARCH_BEFORE` or
 * `RXMACRO_SEARCH_AFTER`. It answers `RXMACRO_NOT_INIT` where the API service is unreachable.
 * See r[native.header.deviation.185].
 */
RexxReturnCode REXXENTRY RexxAddMacro(CSTRING, CSTRING, size_t);
/**
 * Removes the macro of the name, compared without regard to case, from the macrospace. Answers
 * `RXMACRO_OK`, or `RXMACRO_NOT_FOUND` where the macrospace holds no macro of that name. It
 * answers `RXMACRO_NOT_INIT` where the API service is unreachable.
 */
RexxReturnCode REXXENTRY RexxDropMacro(CSTRING);
/**
 * Writes to the file, in this interpreter's own format, the macros that the first count
 * entries of the name list name, or every macro where the list is `NULL`. Answers
 * `RXMACRO_OK`; `RXMACRO_NOT_FOUND` where a listed macro is absent; `RXMACRO_FILE_ERROR` where
 * the file cannot be written or, with no list, the macrospace is empty; and
 * `RXMACRO_NO_STORAGE` where the macros to write exceed the size a macrospace file can hold,
 * as a list that names a macro many times can. It answers `RXMACRO_NOT_INIT` where the API
 * service is unreachable.
 */
RexxReturnCode REXXENTRY RexxSaveMacroSpace(size_t, CSTRING *, CSTRING);
/**
 * Adds to the macrospace the macros the file holds, replacing those of the same name: those
 * that the first count entries of the name list name, or every one where the list is `NULL`; a
 * listed name the file does not hold is skipped. Answers `RXMACRO_OK`, `RXMACRO_FILE_ERROR`
 * where the file cannot be read or is cut short, the macros read before the cut staying
 * loaded, and `RXMACRO_SIGNATURE_ERROR` where it lacks the layout that `RexxSaveMacroSpace`
 * writes. It answers `RXMACRO_NOT_INIT` where the API service is unreachable. See
 * r[native.header.deviation.185].
 */
RexxReturnCode REXXENTRY RexxLoadMacroSpace(size_t, CSTRING *, CSTRING);
/**
 * Looks up the macro of the name, compared without regard to case. Answers `RXMACRO_OK` and
 * writes its search position, `RXMACRO_SEARCH_BEFORE` or `RXMACRO_SEARCH_AFTER`, through the
 * position pointer, or answers `RXMACRO_NOT_FOUND` and writes 0 where the macrospace holds
 * none. It answers `RXMACRO_NOT_INIT` where the API service is unreachable. See
 * r[native.header.deviation.185].
 */
RexxReturnCode REXXENTRY RexxQueryMacro(CSTRING, unsigned short *);
/**
 * Sets the search position of the macro of the name to `RXMACRO_SEARCH_BEFORE` or
 * `RXMACRO_SEARCH_AFTER`. Answers `RXMACRO_OK`, `RXMACRO_NOT_FOUND` where there is no such
 * macro, and `RXMACRO_INVALID_POSITION` for any other position, changing nothing whether or
 * not the macro exists. It answers `RXMACRO_NOT_INIT` where the API service is unreachable.
 * See r[native.header.deviation.185].
 */
RexxReturnCode REXXENTRY RexxReorderMacro(CSTRING, size_t);
/**
 * Removes every macro from the macrospace, which all processes of the user share. Answers
 * `RXMACRO_OK`. It answers `RXMACRO_NOT_INIT` where the API service is unreachable.
 */
RexxReturnCode REXXENTRY RexxClearMacroSpace(void);
/**
 * Creates a queue under the requested name, or a generated one where that is `NULL` or in use,
 * writes its name into the buffer of the given size, and sets the flag to 1 where the
 * requested name was in use, else 0. Answers `RXQUEUE_OK`, `RXQUEUE_BADQNAME` for an invalid
 * name or `SESSION`, `RXQUEUE_NOTINIT` where the service is unreachable, and `RXQUEUE_STORAGE`
 * where the requested name does not fit the buffer or a generated one was cut to fit. A
 * generated name has at least 10 characters. Where it was cut, the queue is still made under
 * the whole generated name, so the name in the buffer names nothing and the queue stays until
 * something deletes it by its whole name.
 */
RexxReturnCode REXXENTRY RexxCreateQueue(char *, size_t, CSTRING, size_t *);
/**
 * Opens the queue of the name, creating it where it does not exist, and sets the flag to 1
 * where it existed already and 0 where it was created. `SESSION`, compared without regard to
 * case, names the session queue. `NULL` does not: it names a queue of its own, apart from the
 * session queue. That queue outlives the process and keeps the API service running until
 * something deletes it. Answers `RXQUEUE_OK`, `RXQUEUE_BADQNAME` for an invalid name, and
 * `RXQUEUE_NOTINIT` where the service is unreachable.
 */
RexxReturnCode REXXENTRY RexxOpenQueue(CSTRING, size_t *);
/**
 * Answers `RXQUEUE_OK` where a queue of the name, compared without regard to case, exists,
 * `RXQUEUE_NOTREG` where none does, `RXQUEUE_BADQNAME` for an invalid name, and
 * `RXQUEUE_NOTINIT` where the service is unreachable. `SESSION` names the session queue, for
 * which it answers `RXQUEUE_OK`. `NULL` names the queue `RexxOpenQueue` makes for `NULL`, not
 * the session queue.
 */
RexxReturnCode REXXENTRY RexxQueueExists(CSTRING);
/**
 * Deletes the queue of the name with the lines it holds. Answers `RXQUEUE_OK`,
 * `RXQUEUE_NOTREG` where there is no such queue, `RXQUEUE_ACCESS` where a pull waits on it,
 * `RXQUEUE_BADQNAME` for an invalid name or `SESSION`, and `RXQUEUE_NOTINIT` where the service
 * is unreachable. `NULL` names the queue `RexxOpenQueue` makes for `NULL`, not the session
 * queue.
 */
RexxReturnCode REXXENTRY RexxDeleteQueue(CSTRING);
/**
 * Writes through the count pointer the number of lines the queue of the name holds, where
 * `NULL` or `SESSION` names the session queue. Answers `RXQUEUE_OK`, `RXQUEUE_NOTREG` with a
 * count of 0 where there is no such queue, `RXQUEUE_BADQNAME` for an invalid name, and
 * `RXQUEUE_NOTINIT` where the service is unreachable.
 */
RexxReturnCode REXXENTRY RexxQueryQueue(CSTRING, size_t *);
/**
 * Adds the bytes the `CONSTRXSTRING` holds as a line of the queue of the name, at its back for
 * `RXQUEUE_FIFO` and at its front for `RXQUEUE_LIFO`. `NULL` or `SESSION` names the session
 * queue. Answers `RXQUEUE_OK`, `RXQUEUE_PRIORITY` for any other flag, `RXQUEUE_NOTREG` where
 * there is no such queue, `RXQUEUE_BADQNAME` for an invalid name, and `RXQUEUE_NOTINIT` where
 * the service is unreachable.
 */
RexxReturnCode REXXENTRY RexxAddQueue(CSTRING, CONSTRXSTRING *, size_t);
/**
 * Takes the first line of the queue of the name (`NULL` or `SESSION`: the session queue) into
 * the `RXSTRING`'s buffer, with no NUL after it, where it is shorter than that, else into a
 * new NUL-terminated block for `RexxFreeMemory`. It writes the local time the line was added,
 * months from 0 and years from 1900, with `hundredths` and `microseconds` 0. A `NULL`
 * `RXSTRING` pointer takes the line and discards it. Answers `RXQUEUE_OK`; `RXQUEUE_EMPTY` for
 * an empty queue under `RXQUEUE_NOWAIT`, where `RXQUEUE_WAIT` waits instead;
 * `RXQUEUE_BADWAITFLAG` for any other flag; `RXQUEUE_NOTREG` where there is no such queue;
 * `RXQUEUE_BADQNAME` for an invalid name; `RXQUEUE_NOTINIT` where the service is unreachable;
 * and `RXQUEUE_MEMFAIL` where no block can be allocated, the line then being lost.
 */
RexxReturnCode REXXENTRY RexxPullFromQueue(CSTRING, RXSTRING *, RexxQueueTime *, size_t);
/**
 * Removes every line from the queue of the name, which stays in place; `NULL` or `SESSION`
 * names the session queue. Answers `RXQUEUE_OK`, `RXQUEUE_NOTREG` where there is no such
 * queue, `RXQUEUE_BADQNAME` for an invalid name, and `RXQUEUE_NOTINIT` where the service is
 * unreachable.
 */
RexxReturnCode REXXENTRY RexxClearQueue(CSTRING);
/**
 * Allocates a block of the given number of bytes with the C library's `malloc`, so that
 * `RexxFreeMemory` or `free` releases it. Answers `NULL` where the block cannot be
 * allocated.
 */
void *REXXENTRY RexxAllocateMemory(size_t);
/**
 * Releases a block that `RexxAllocateMemory` answered, or that the API allocated for the
 * caller, such as a pulled queue line too long for the caller's buffer. A `NULL` block
 * is allowed. Answers 0.
 */
RexxReturnCode REXXENTRY RexxFreeMemory(void *);

typedef int (REXXENTRY *PFNREXXSTART)(size_t, CONSTRXSTRING *, CSTRING, RXSTRING *, CSTRING, int, RXSYSEXIT *, short *, RXSTRING *);
typedef void (REXXENTRY *PFNREXXWAITFORTERMINATION)(void);
typedef RexxReturnCode (REXXENTRY *PFNREXXDIDREXXTERMINATE)(void);
typedef RexxReturnCode (REXXENTRY *PFNREXXSHUTDOWNAPI)(void);
typedef RexxReturnCode (REXXENTRY *PFNREXXTRANSLATEPROGRAM)(CSTRING, CSTRING, RXSYSEXIT *);
typedef RexxReturnCode (REXXENTRY *PFNREXXTRANSLATEINSTOREPROGRAM)(CSTRING, CONSTRXSTRING *, RXSTRING *);
typedef char *(REXXENTRY *PFNGETVERSIONINFORMATION)(void);
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERSUBCOMDLL)(CSTRING, CSTRING, CSTRING, char *, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERSUBCOMEXE)(CSTRING, REXXPFN, char *);
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYSUBCOM)(CSTRING, CSTRING, unsigned short *, char *);
typedef RexxReturnCode (REXXENTRY *PFNREXXDEREGISTERSUBCOM)(CSTRING, CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXVARIABLEPOOL)(SHVBLOCK *);
typedef RexxReturnCode (REXXENTRY *PFNREXXCALLBACK)(CSTRING, size_t, CONSTRXSTRING *, short *, RXSTRING *);
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERFUNCTIONDLL)(CSTRING, CSTRING, CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERFUNCTIONEXE)(CSTRING, REXXPFN);
typedef RexxReturnCode (REXXENTRY *PFNREXXDEREGISTERFUNCTION)(CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYFUNCTION)(CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTEREXITDLL)(CSTRING, CSTRING, CSTRING, char *, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTEREXITEXE)(CSTRING, REXXPFN, char *);
typedef RexxReturnCode (REXXENTRY *PFNREXXDEREGISTEREXIT)(CSTRING, CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYEXIT)(CSTRING, CSTRING, unsigned short *, char *);
typedef RexxReturnCode (REXXENTRY *PFNREXXSETHALT)(process_id_t, thread_id_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXSETTRACE)(process_id_t, thread_id_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXRESETTRACE)(process_id_t, thread_id_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXADDMACRO)(CSTRING, CSTRING, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXDROPMACRO)(CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXSAVEMACROSPACE)(size_t, CSTRING *, CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXLOADMACROSPACE)(size_t, CSTRING *, CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYMACRO)(CSTRING, unsigned short *);
typedef RexxReturnCode (REXXENTRY *PFNREXXREORDERMACRO)(CSTRING, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXCLEARMACROSPACE)(void);
typedef RexxReturnCode (REXXENTRY *PFNREXXCREATEQUEUE)(char *, size_t, CSTRING, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXOPENQUEUE)(CSTRING, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXQUEUEEXISTS)(CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXDELETEQUEUE)(CSTRING);
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYQUEUE)(CSTRING, size_t *);
typedef RexxReturnCode (REXXENTRY *PFNREXXADDQUEUE)(CSTRING, CONSTRXSTRING *, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXPULLFROMQUEUE)(CSTRING, RXSTRING *, RexxQueueTime *, size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXCLEARQUEUE)(CSTRING);
typedef void *(REXXENTRY *PFNREXXALLOCATEMEMORY)(size_t);
typedef RexxReturnCode (REXXENTRY *PFNREXXFREEMEMORY)(void *);

#define REXXSTART RexxStart
#define REXXWAITFORTERMINATION RexxWaitForTermination
#define REXXDIDREXXTERMINATE RexxDidRexxTerminate
#define REXXSHUTDOWNAPI RexxShutDownAPI
#define REXXTRANSLATEPROGRAM RexxTranslateProgram
#define REXXTRANSLATEINSTOREPROGRAM RexxTranslateInstoreProgram
#define REXXGETVERSIONINFORMATON RexxGetVersionInformation
#define REXXREGISTERSUBCOMDLL RexxRegisterSubcomDll
#define REXXREGISTERSUBCOMEXE RexxRegisterSubcomExe
#define REXXQUERYSUBCOM RexxQuerySubcom
#define REXXDEREGISTERSUBCOM RexxDeregisterSubcom
#define REXXVARIABLEPOOL RexxVariablePool
#define REXXCALLBACK RexxCallBack
#define REXXREGISTERFUNCTIONDLL RexxRegisterFunctionDll
#define REXXREGISTERFUNCTIONEXE RexxRegisterFunctionExe
#define REXXDEREGISTERFUNCTION RexxDeregisterFunction
#define REXXQUERYFUNCTION RexxQueryFunction
#define REXXREGISTEREXITDLL RexxRegisterExitDll
#define REXXREGISTEREXITEXE RexxRegisterExitExe
#define REXXDEREGISTEREXIT RexxDeregisterExit
#define REXXQUERYEXIT RexxQueryExit
#define REXXSETHALT RexxSetHalt
#define REXXSETTRACE RexxSetTrace
#define REXXRESETTRACE RexxResetTrace
#define REXXADDMACRO RexxAddMacro
#define REXXDROPMACRO RexxDropMacro
#define REXXSAVEMACROSPACE RexxSaveMacroSpace
#define REXXLOADMACROSPACE RexxLoadMacroSpace
#define REXXQUERYMACRO RexxQueryMacro
#define REXXREORDERMACRO RexxReorderMacro
#define REXXCLEARMACROSPACE RexxClearMacroSpace
/* END GENERATED exports */

#ifdef __cplusplus
}
#endif

/* The exports whose signatures name a type of this platform's. */
#include "rexxplatformapis.h"

#endif
