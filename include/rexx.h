/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/**
 * @file
 * The classic Rexx programming interface: the scalar and object handle types,
 * the string, exit and shared-variable structures, the queue time stamp, the
 * system exit parameter blocks, the handler types, and the functions the
 * interpreter and the API libraries export.
 */

/*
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

/**
 * The calling convention of a function the interpreter calls, the other name of
 * `REXXENTRY`. See r[native.header.platform].
 */
#define RexxEntry REXXENTRY

/* BEGIN GENERATED typedefs */
/**
 * A signed integer as wide as a pointer. See r[native.header.scalars].
 */
typedef ssize_t wholenumber_t;
/**
 * An unsigned size or count, as wide as `size_t`. See r[native.header.scalars].
 */
typedef size_t stringsize_t;
/**
 * A truth value as wide as `size_t`: 0 is false and anything else is true.
 * See r[native.header.scalars].
 */
typedef size_t logical_t;
/**
 * A pointer to a NUL-terminated string that is only read. See r[native.header.scalars].
 */
typedef const char *CSTRING;
/**
 * An untyped pointer. See r[native.header.scalars].
 */
typedef void *POINTER;
/**
 * The return code of a classic interface function, and of `RexxCreateInterpreter`.
 * See r[native.header.scalars].
 */
typedef int RexxReturnCode;
/* END GENERATED typedefs */

/**
 * The parameter block an exit handler receives; its layout is the one the
 * exit's function code names. See r[native.header.scalars].
 */
typedef char *PEXIT;

/* BEGIN GENERATED handles */
#ifdef __cplusplus
}
/**
 * The object a `RexxObjectPtr` refers to.
 */
struct _RexxObjectPtr {};
/**
 * The object a `RexxStringObject` refers to.
 * A `RexxStringObject` converts to `RexxObjectPtr`.
 */
struct _RexxStringObject : public _RexxObjectPtr {};
/**
 * The object a `RexxBufferStringObject` refers to.
 * A `RexxBufferStringObject` converts to `RexxStringObject`.
 */
struct _RexxBufferStringObject : public _RexxStringObject {};
/**
 * The object a `RexxArrayObject` refers to.
 * A `RexxArrayObject` converts to `RexxObjectPtr`.
 */
struct _RexxArrayObject : public _RexxObjectPtr {};
/**
 * The object a `RexxBufferObject` refers to.
 * A `RexxBufferObject` converts to `RexxObjectPtr`.
 */
struct _RexxBufferObject : public _RexxObjectPtr {};
/**
 * The object a `RexxPointerObject` refers to.
 * A `RexxPointerObject` converts to `RexxObjectPtr`.
 */
struct _RexxPointerObject : public _RexxObjectPtr {};
/**
 * The object a `RexxMethodObject` refers to.
 * A `RexxMethodObject` converts to `RexxObjectPtr`.
 */
struct _RexxMethodObject : public _RexxObjectPtr {};
/**
 * The object a `RexxRoutineObject` refers to.
 * A `RexxRoutineObject` converts to `RexxObjectPtr`.
 */
struct _RexxRoutineObject : public _RexxObjectPtr {};
/**
 * The object a `RexxPackageObject` refers to.
 * A `RexxPackageObject` converts to `RexxObjectPtr`.
 */
struct _RexxPackageObject : public _RexxObjectPtr {};
/**
 * The object a `RexxClassObject` refers to.
 * A `RexxClassObject` converts to `RexxObjectPtr`.
 */
struct _RexxClassObject : public _RexxObjectPtr {};
/**
 * The object a `RexxDirectoryObject` refers to.
 * A `RexxDirectoryObject` converts to `RexxObjectPtr`.
 */
struct _RexxDirectoryObject : public _RexxObjectPtr {};
/**
 * The object a `RexxStringTableObject` refers to.
 * A `RexxStringTableObject` converts to `RexxObjectPtr`.
 */
struct _RexxStringTableObject : public _RexxObjectPtr {};
/**
 * The object a `RexxSupplierObject` refers to.
 * A `RexxSupplierObject` converts to `RexxObjectPtr`.
 */
struct _RexxSupplierObject : public _RexxObjectPtr {};
/**
 * The object a `RexxStemObject` refers to.
 * A `RexxStemObject` converts to `RexxObjectPtr`.
 */
struct _RexxStemObject : public _RexxObjectPtr {};
/**
 * The object a `RexxMutableBufferObject` refers to.
 * A `RexxMutableBufferObject` converts to `RexxObjectPtr`.
 */
struct _RexxMutableBufferObject : public _RexxObjectPtr {};
/**
 * The object a `RexxVariableReferenceObject` refers to.
 * A `RexxVariableReferenceObject` converts to `RexxObjectPtr`.
 */
struct _RexxVariableReferenceObject : public _RexxObjectPtr {};
/**
 * A reference to any Rexx object. See r[native.header.handles].
 */
typedef _RexxObjectPtr *RexxObjectPtr;
/**
 * A reference to a String. See r[native.header.handles].
 */
typedef _RexxStringObject *RexxStringObject;
/**
 * A reference to a String made by `NewBufferString`, whose bytes may be written
 * until it is finished. See r[native.header.handles].
 */
typedef _RexxBufferStringObject *RexxBufferStringObject;
/**
 * A reference to an Array. See r[native.header.handles].
 */
typedef _RexxArrayObject *RexxArrayObject;
/**
 * A reference to a Buffer, a block of bytes. See r[native.header.handles].
 */
typedef _RexxBufferObject *RexxBufferObject;
/**
 * A reference to a Pointer, which wraps an address. See r[native.header.handles].
 */
typedef _RexxPointerObject *RexxPointerObject;
/**
 * A reference to a Method. See r[native.header.handles].
 */
typedef _RexxMethodObject *RexxMethodObject;
/**
 * A reference to a Routine. See r[native.header.handles].
 */
typedef _RexxRoutineObject *RexxRoutineObject;
/**
 * A reference to a Package. See r[native.header.handles].
 */
typedef _RexxPackageObject *RexxPackageObject;
/**
 * A reference to a Class. See r[native.header.handles].
 */
typedef _RexxClassObject *RexxClassObject;
/**
 * A reference to a Directory. See r[native.header.handles].
 */
typedef _RexxDirectoryObject *RexxDirectoryObject;
/**
 * A reference to a StringTable. See r[native.header.handles].
 */
typedef _RexxStringTableObject *RexxStringTableObject;
/**
 * A reference to a Supplier. See r[native.header.handles].
 */
typedef _RexxSupplierObject *RexxSupplierObject;
/**
 * A reference to a Stem. See r[native.header.handles].
 */
typedef _RexxStemObject *RexxStemObject;
/**
 * A reference to a MutableBuffer. See r[native.header.handles].
 */
typedef _RexxMutableBufferObject *RexxMutableBufferObject;
/**
 * A reference to a VariableReference. See r[native.header.handles].
 */
typedef _RexxVariableReferenceObject *RexxVariableReferenceObject;
extern "C" {
#else
/**
 * A reference to any Rexx object. See r[native.header.handles].
 */
typedef struct _RexxObjectPtr *RexxObjectPtr;
/**
 * A reference to a String. See r[native.header.handles].
 */
typedef struct _RexxStringObject *RexxStringObject;
/**
 * A reference to a String made by `NewBufferString`, whose bytes may be written
 * until it is finished. See r[native.header.handles].
 */
typedef struct _RexxBufferStringObject *RexxBufferStringObject;
/**
 * A reference to an Array. See r[native.header.handles].
 */
typedef struct _RexxArrayObject *RexxArrayObject;
/**
 * A reference to a Buffer, a block of bytes. See r[native.header.handles].
 */
typedef struct _RexxBufferObject *RexxBufferObject;
/**
 * A reference to a Pointer, which wraps an address. See r[native.header.handles].
 */
typedef struct _RexxPointerObject *RexxPointerObject;
/**
 * A reference to a Method. See r[native.header.handles].
 */
typedef struct _RexxMethodObject *RexxMethodObject;
/**
 * A reference to a Routine. See r[native.header.handles].
 */
typedef struct _RexxRoutineObject *RexxRoutineObject;
/**
 * A reference to a Package. See r[native.header.handles].
 */
typedef struct _RexxPackageObject *RexxPackageObject;
/**
 * A reference to a Class. See r[native.header.handles].
 */
typedef struct _RexxClassObject *RexxClassObject;
/**
 * A reference to a Directory. See r[native.header.handles].
 */
typedef struct _RexxDirectoryObject *RexxDirectoryObject;
/**
 * A reference to a StringTable. See r[native.header.handles].
 */
typedef struct _RexxStringTableObject *RexxStringTableObject;
/**
 * A reference to a Supplier. See r[native.header.handles].
 */
typedef struct _RexxSupplierObject *RexxSupplierObject;
/**
 * A reference to a Stem. See r[native.header.handles].
 */
typedef struct _RexxStemObject *RexxStemObject;
/**
 * A reference to a MutableBuffer. See r[native.header.handles].
 */
typedef struct _RexxMutableBufferObject *RexxMutableBufferObject;
/**
 * A reference to a VariableReference. See r[native.header.handles].
 */
typedef struct _RexxVariableReferenceObject *RexxVariableReferenceObject;
#endif
/* END GENERATED handles */

/* BEGIN GENERATED structs */
/**
 * The struct `_RXSTRING` by its type name; see its definition.
 */
typedef struct _RXSTRING RXSTRING;
/**
 * The struct `_CONSTRXSTRING` by its type name; see its definition.
 */
typedef struct _CONSTRXSTRING CONSTRXSTRING;
/**
 * The struct `_RXSYSEXIT` by its type name; see its definition.
 */
typedef struct _RXSYSEXIT RXSYSEXIT;
/**
 * The struct `_SHVBLOCK` by its type name; see its definition.
 */
typedef struct _SHVBLOCK SHVBLOCK;
/**
 * The struct `_RexxQueueTime` by its type name; see its definition.
 */
typedef struct _RexxQueueTime RexxQueueTime;
/**
 * The struct `_RexxConditionData` by its type name; see its definition.
 */
typedef struct _RexxConditionData RexxConditionData;

/**
 * A counted byte string with a writable buffer. See r[native.header.rxstring].
 */
struct _RXSTRING {
    /**
     * The length of the string in bytes. Where the string is a buffer handed out to be
     * filled, the buffer's size until the result is written.
     */
    size_t strlength;
    /**
     * The address of the string's first byte, in a writable buffer; NULL stands for no
     * string. See r[native.header.rxstring].
     */
    char *strptr;
};

/**
 * A counted byte string with a read-only buffer. See r[native.header.rxstring].
 */
struct _CONSTRXSTRING {
    /**
     * The length of the string in bytes.
     */
    size_t strlength;
    /**
     * The address of the string's first byte, which the receiver only reads unless a request
     * says it writes it, as `RXSHV_NEXTV` writes `SHVBLOCK`'s `shvname`; NULL stands for no
     * string. See r[native.header.rxstring].
     */
    const char *strptr;
};

/**
 * A classic system exit registration name and the exit code it serves.
 */
struct _RXSYSEXIT {
    /**
     * The NUL-terminated name an exit handler was registered under with
     * `RexxRegisterExitExe` or `RexxRegisterExitDll`. The interpreter resolves it when
     * it installs the exits, and a name it cannot resolve installs nothing.
     */
    const char *sysexit_name;
    /**
     * The function code of the exit the handler serves, such as `RXFNC` or `RXSIO`.
     * The entry whose code is `RXENDLST` ends the list.
     */
    int sysexit_code;
};

/**
 * One variable-pool operation, with a link to the next request.
 */
struct _SHVBLOCK {
    /**
     * The next request of the chain, set by the caller; NULL ends it.
     */
    SHVBLOCK *shvnext;
    /**
     * The variable's name, set by the caller for a request that takes one. For
     * `RXSHV_NEXTV` the interpreter writes the next name into it instead, into the
     * caller's buffer of `strlength` bytes or, where `strptr` is NULL, a block it
     * allocates.
     */
    CONSTRXSTRING shvname;
    /**
     * The value: the caller sets it for a set request. For a fetch, `RXSHV_NEXTV` or
     * `RXSHV_PRIV` the interpreter writes the value into the caller's buffer of `strlength`
     * bytes, setting the length written, or into a block it allocates where `strptr` is NULL.
     */
    RXSTRING shvvalue;
    /**
     * The whole length of the name `RXSHV_NEXTV` answers, set by the interpreter. No request
     * reads it, and the others leave it as it was.
     */
    size_t shvnamelen;
    /**
     * The whole length of the value a fetch, `RXSHV_NEXTV` or `RXSHV_PRIV` answers, set by the
     * interpreter; it exceeds `shvvalue.strlength` where the value was truncated.
     */
    size_t shvvaluelen;
    /**
     * The request's function code, from `RXSHV_SET` to `RXSHV_PRIV`, set by the
     * caller.
     */
    unsigned char shvcode;
    /**
     * The request's return code, set by the interpreter: `RXSHV_OK`, or flags such as
     * `RXSHV_NEWV`, `RXSHV_TRUNC` and `RXSHV_BADF` OR'ed together.
     */
    unsigned char shvret;
};

/**
 * The timestamp returned by the extended queue pull. See r[native.header.queue-time].
 */
struct _RexxQueueTime {
    /**
     * The hour the item was queued, 0 to 23, in the API service's local time.
     * `RexxPullFromQueue` sets it.
     */
    uint16_t hours;
    /**
     * The minute the item was queued, 0 to 59. `RexxPullFromQueue` sets it.
     */
    uint16_t minutes;
    /**
     * The second the item was queued. `RexxPullFromQueue` sets it.
     */
    uint16_t seconds;
    /**
     * The fraction of the second in hundredths, which `RexxPullFromQueue` sets to 0.
     * See r[native.header.queue-time].
     */
    uint16_t hundredths;
    /**
     * The day of the month the item was queued, 1 to 31. `RexxPullFromQueue` sets it.
     */
    uint16_t day;
    /**
     * The month the item was queued, counted from 0 for January. `RexxPullFromQueue`
     * sets it.
     */
    uint16_t month;
    /**
     * The year the item was queued, counted from 1900. `RexxPullFromQueue` sets it.
     */
    uint16_t year;
    /**
     * The day of the week the item was queued, counted from 0 for Sunday.
     * `RexxPullFromQueue` sets it.
     */
    uint16_t weekday;
    /**
     * The fraction of the second in microseconds, which `RexxPullFromQueue` sets to 0.
     */
    uint32_t microseconds;
    /**
     * The day of the year the item was queued, counted from 0. `RexxPullFromQueue`
     * sets it.
     */
    uint32_t yearday;
};

/**
 * `RexxConditionData`: a condition's code, return code, message, error
 * text, line and program, with the texts as strings. No function of the
 * interface takes or fills one. See r[native.calls.condition-data].
 */
struct _RexxConditionData {
    /**
     * The condition's code. See r[native.calls.condition-data].
     */
    wholenumber_t code;
    /**
     * The condition's return code. See r[native.calls.condition-data].
     */
    wholenumber_t rc;
    /**
     * The condition's secondary message. See r[native.calls.condition-data].
     */
    RXSTRING message;
    /**
     * The condition's error text. See r[native.calls.condition-data].
     */
    RXSTRING errortext;
    /**
     * The number of the line the condition was raised on. See
     * r[native.calls.condition-data].
     */
    size_t position;
    /**
     * The name of the program that was running. See r[native.calls.condition-data].
     */
    RXSTRING program;
};

/**
 * The flags of an external function exit's block. See r[native.header.exit-flags].
 */
typedef struct _RXFNC_FLAGS {
    /**
     * Set where the function was found but refused the call.
     */
    unsigned rxfferr : 1;
    /**
     * Set where the function was not found.
     */
    unsigned rxffnfnd : 1;
    /**
     * Set where the call is a CALL instruction, which needs no result.
     */
    unsigned rxffsub : 1;
} RXFNC_FLAGS;
/**
 * The flags of an object function exit's block. See r[native.header.exit-flags].
 */
typedef struct _RXOFNC_FLAGS {
    /**
     * Set where the function was found but refused the call.
     */
    unsigned rxfferr : 1;
    /**
     * Set where the function was not found.
     */
    unsigned rxffnfnd : 1;
    /**
     * Set where the call is a CALL instruction, which needs no result.
     */
    unsigned rxffsub : 1;
} RXOFNC_FLAGS;
/**
 * The flags of a scripting function exit's block. See r[native.header.exit-flags].
 */
typedef struct _RXEXF_FLAGS {
    /**
     * Set where the function was found but refused the call.
     */
    unsigned rxfferr : 1;
    /**
     * Set where the function was not found.
     */
    unsigned rxffnfnd : 1;
    /**
     * Set where the call is a CALL instruction, which needs no result.
     */
    unsigned rxffsub : 1;
} RXEXF_FLAGS;
/**
 * The flags of a command exit's block. See r[native.header.exit-flags].
 */
typedef struct _RXCMD_FLAGS {
    /**
     * Set where the command failed, which raises FAILURE.
     */
    unsigned rxfcfail : 1;
    /**
     * Set where the command ended in error, which raises ERROR.
     */
    unsigned rxfcerr : 1;
} RXCMD_FLAGS;
/**
 * The flags of a queue push exit's block. See r[native.header.exit-flags].
 */
typedef struct _RXMSQ_FLAGS {
    /**
     * Set where the line goes on the queue last in, first out.
     */
    unsigned rxfmlifo : 1;
} RXMSQ_FLAGS;
/**
 * The flags of a halt test exit's block. See r[native.header.exit-flags].
 */
typedef struct _RXHLT_FLAGS {
    /**
     * Set where a halt is to be raised.
     */
    unsigned rxfhhalt : 1;
} RXHLT_FLAGS;
/**
 * The flags of a trace test exit's block. See r[native.header.exit-flags].
 */
typedef struct _RXTRC_FLAGS {
    /**
     * Set where interactive tracing is to be on.
     */
    unsigned rxftrace : 1;
} RXTRC_FLAGS;

/**
 * The struct `_RXFNCCAL_PARM` by its type name; see its definition.
 */
typedef struct _RXFNCCAL_PARM RXFNCCAL_PARM;
/**
 * The struct `_RXOFNCCAL_PARM` by its type name; see its definition.
 */
typedef struct _RXOFNCCAL_PARM RXOFNCCAL_PARM;
/**
 * The struct `_RXEXFCAL_PARM` by its type name; see its definition.
 */
typedef struct _RXEXFCAL_PARM RXEXFCAL_PARM;
/**
 * The struct `_RXCMDHST_PARM` by its type name; see its definition.
 */
typedef struct _RXCMDHST_PARM RXCMDHST_PARM;
/**
 * The struct `_RXMSQPSH_PARM` by its type name; see its definition.
 */
typedef struct _RXMSQPSH_PARM RXMSQPSH_PARM;
/**
 * The struct `_RXSIOSAY_PARM` by its type name; see its definition.
 */
typedef struct _RXSIOSAY_PARM RXSIOSAY_PARM;
/**
 * The struct `_RXSIOTRC_PARM` by its type name; see its definition.
 */
typedef struct _RXSIOTRC_PARM RXSIOTRC_PARM;
/**
 * The struct `_RXVARNOVALUE_PARM` by its type name; see its definition.
 */
typedef struct _RXVARNOVALUE_PARM RXVARNOVALUE_PARM;
/**
 * The struct `_RXVALCALL_PARM` by its type name; see its definition.
 */
typedef struct _RXVALCALL_PARM RXVALCALL_PARM;
/**
 * The struct `_RXMSQPLL_PARM` by its type name; see its definition.
 */
typedef struct _RXMSQPLL_PARM RXMSQPLL_PARM;
/**
 * The struct `_RXMSQSIZ_PARM` by its type name; see its definition.
 */
typedef struct _RXMSQSIZ_PARM RXMSQSIZ_PARM;
/**
 * The struct `_RXMSQNAM_PARM` by its type name; see its definition.
 */
typedef struct _RXMSQNAM_PARM RXMSQNAM_PARM;
/**
 * The struct `_RXSIOTRD_PARM` by its type name; see its definition.
 */
typedef struct _RXSIOTRD_PARM RXSIOTRD_PARM;
/**
 * The struct `_RXSIODTR_PARM` by its type name; see its definition.
 */
typedef struct _RXSIODTR_PARM RXSIODTR_PARM;
/**
 * The struct `_RXHLTTST_PARM` by its type name; see its definition.
 */
typedef struct _RXHLTTST_PARM RXHLTTST_PARM;
/**
 * The struct `_RXTRCTST_PARM` by its type name; see its definition.
 */
typedef struct _RXTRCTST_PARM RXTRCTST_PARM;

/**
 * The function name, arguments, and return buffer of a classic function exit.
 */
struct _RXFNCCAL_PARM {
    /**
     * The flag word. The interpreter sets `rxffsub` for a CALL and clears the rest;
     * the handler sets `rxfferr` to refuse the call or `rxffnfnd` where it has no such
     * function. See r[native.header.exit-flags].
     */
    RXFNC_FLAGS rxfnc_flags;
    /**
     * The NUL-terminated name the function was called by, set by the interpreter.
     */
    const char *rxfnc_name;
    /**
     * The length of `rxfnc_name` in bytes, without its NUL.
     */
    unsigned short rxfnc_namel;
    /**
     * The NUL-terminated name of the current queue, set by the interpreter.
     */
    const char *rxfnc_que;
    /**
     * The length of `rxfnc_que` in bytes, without its NUL.
     */
    unsigned short rxfnc_quel;
    /**
     * The number of arguments in `rxfnc_argv`, set by the interpreter.
     */
    unsigned short rxfnc_argc;
    /**
     * The arguments as strings, in order, set by the interpreter; an omitted argument
     * has a NULL `strptr`.
     */
    CONSTRXSTRING *rxfnc_argv;
    /**
     * The result: on entry a 256-byte buffer the interpreter supplies. The handler
     * writes the result there or points it at a block from `malloc`, which the
     * interpreter frees; a NULL pointer is no result.
     */
    RXSTRING rxfnc_retc;
};

/**
 * The function name, argument objects, and result object of an object function exit.
 */
struct _RXOFNCCAL_PARM {
    /**
     * The flag word. The interpreter sets `rxffsub` for a CALL and clears the rest;
     * the handler sets `rxfferr` to refuse the call or `rxffnfnd` where it has no such
     * function. See r[native.header.exit-flags].
     */
    RXOFNC_FLAGS rxfnc_flags;
    /**
     * The name the function was called by, set by the interpreter.
     */
    CONSTRXSTRING rxfnc_name;
    /**
     * The number of argument objects in `rxfnc_argv`, set by the interpreter.
     */
    size_t rxfnc_argc;
    /**
     * The argument objects, in order, set by the interpreter; an omitted argument is a
     * null object.
     */
    RexxObjectPtr *rxfnc_argv;
    /**
     * The result object the handler sets, null on entry. Null is no result.
     */
    RexxObjectPtr rxfnc_retc;
};

/**
 * The function name, argument objects, and result object of an object function exit.
 */
struct _RXEXFCAL_PARM {
    /**
     * The flag word. The interpreter sets `rxffsub` for a CALL and clears the rest;
     * the handler sets `rxfferr` to refuse the call or `rxffnfnd` where it has no such
     * function. See r[native.header.exit-flags].
     */
    RXEXF_FLAGS rxfnc_flags;
    /**
     * The name the function was called by, set by the interpreter.
     */
    CONSTRXSTRING rxfnc_name;
    /**
     * The number of argument objects in `rxfnc_argv`, set by the interpreter.
     */
    size_t rxfnc_argc;
    /**
     * The argument objects, in order, set by the interpreter; an omitted argument is a
     * null object.
     */
    RexxObjectPtr *rxfnc_argv;
    /**
     * The result object the handler sets, null on entry. Null is no result.
     */
    RexxObjectPtr rxfnc_retc;
};

/**
 * The command environment, command text, and result of a command exit.
 */
struct _RXCMDHST_PARM {
    /**
     * The flag word, clear on entry. The handler sets `rxfcfail` for a command that
     * failed, which raises FAILURE, or `rxfcerr` for one that ended in error, which
     * raises ERROR. See r[native.header.exit-flags].
     */
    RXCMD_FLAGS rxcmd_flags;
    /**
     * The NUL-terminated name of the environment the command is sent to, set by the
     * interpreter.
     */
    const char *rxcmd_address;
    /**
     * The length of `rxcmd_address` in bytes, without its NUL.
     */
    unsigned short rxcmd_addressl;
    /**
     * Unused: the interpreter sets it to NULL and does not read it.
     */
    const char *rxcmd_dll;
    /**
     * Unused: the interpreter sets it to 0 and does not read it.
     */
    unsigned short rxcmd_dll_len;
    /**
     * The command text, set by the interpreter.
     */
    CONSTRXSTRING rxcmd_command;
    /**
     * The command's return code as a string: on entry a 256-byte buffer the interpreter
     * supplies. The handler writes the code there or points it at a block from `malloc`, which
     * the interpreter frees. Where the handler leaves `strptr` NULL, the command's result is
     * an empty string and RC is 0.
     */
    RXSTRING rxcmd_retc;
};

/**
 * The line and insertion mode of a queue push exit.
 */
struct _RXMSQPSH_PARM {
    /**
     * The flag word, set by the interpreter: `rxfmlifo` for a PUSH, clear for a QUEUE.
     * See r[native.header.exit-flags].
     */
    RXMSQ_FLAGS rxmsq_flags;
    /**
     * The line to put on the queue, set by the interpreter. A handler that handles the
     * exit takes the line, and the interpreter queues nothing.
     */
    CONSTRXSTRING rxmsq_value;
};

/**
 * The text passed to a SAY or trace output exit.
 */
struct _RXSIOSAY_PARM {
    /**
     * The line to write, set by the interpreter for SAY or for a trace line. A handler
     * that handles the exit has written it, and the interpreter writes nothing.
     */
    CONSTRXSTRING rxsio_string;
};

/**
 * The text passed to a SAY or trace output exit.
 */
struct _RXSIOTRC_PARM {
    /**
     * The line to write, set by the interpreter for SAY or for a trace line. A handler
     * that handles the exit has written it, and the interpreter writes nothing.
     */
    CONSTRXSTRING rxsio_string;
};

/**
 * The variable name and replacement value of a NOVALUE exit.
 */
struct _RXVARNOVALUE_PARM {
    /**
     * The name of the variable that has no value, set by the interpreter.
     */
    RexxStringObject variable_name;
    /**
     * The value the handler gives the variable, null on entry. The interpreter assigns it to
     * the variable and uses it, a null standing for `.nil`.
     */
    RexxObjectPtr value;
};

/**
 * The selector, variable name, and value of a VALUE exit.
 */
struct _RXVALCALL_PARM {
    /**
     * The selector the VALUE call names, set by the interpreter.
     */
    RexxStringObject selector;
    /**
     * The name the VALUE call gives, set by the interpreter.
     */
    RexxStringObject variable_name;
    /**
     * On entry the new value the VALUE call gives, or null where it gives none. The handler
     * replaces it with the old value, which VALUE answers; a null it leaves stands for `.nil`.
     */
    RexxObjectPtr value;
};

/**
 * `RXMSQPLL_PARM`: the line a queue exit pulls.
 */
struct _RXMSQPLL_PARM {
    /**
     * The line the handler pulls: on entry a 256-byte buffer the interpreter supplies. The
     * handler writes the line there or points it at a block from `malloc`, which the
     * interpreter frees. Where the handler leaves `strptr` NULL, PULL and a LINEIN on the
     * queue read `.nil`.
     */
    RXSTRING rxmsq_retc;
};

/**
 * `RXMSQSIZ_PARM`: the number of lines a queue exit reports.
 */
struct _RXMSQSIZ_PARM {
    /**
     * The number of lines on the queue, which the handler sets and `QUEUED` answers.
     * The interpreter sets it to 0 before the call.
     */
    size_t rxmsq_size;
};

/**
 * `RXMSQNAM_PARM`: the queue name a queue exit sets.
 */
struct _RXMSQNAM_PARM {
    /**
     * On entry the queue name that the `RXQUEUE` function's `Set` option was given, in a
     * buffer the interpreter supplies. The handler may write another name there or point it at
     * a block from `malloc`; the name it leaves is the one set.
     */
    RXSTRING rxmsq_name;
};

/**
 * `RXSIOTRD_PARM`: the line a terminal read exit answers.
 */
struct _RXSIOTRD_PARM {
    /**
     * The line read from the terminal, which the handler writes into the 256-byte
     * buffer the interpreter supplies or into a block from `malloc`. A NULL pointer
     * reads as an empty line.
     */
    RXSTRING rxsiotrd_retc;
};

/**
 * `RXSIODTR_PARM`: the line a debug read exit answers.
 */
struct _RXSIODTR_PARM {
    /**
     * The line an interactive trace pause reads, which the handler writes into the
     * 256-byte buffer the interpreter supplies or into a block from `malloc`. A NULL
     * pointer reads as an empty line.
     */
    RXSTRING rxsiodtr_retc;
};

/**
 * `RXHLTTST_PARM`: the flag a halt test exit sets.
 */
struct _RXHLTTST_PARM {
    /**
     * The flag word, clear on entry. For `RXHLTTST` the handler sets `rxfhhalt` to have a HALT
     * condition raised; `RXHLTCLR` gets the same block, where the flag does nothing. See
     * r[native.header.exit-flags].
     */
    RXHLT_FLAGS rxhlt_flags;
};

/**
 * `RXTRCTST_PARM`: the flag a trace test exit sets.
 */
struct _RXTRCTST_PARM {
    /**
     * The flag word, clear on entry. The handler sets `rxftrace` to turn interactive
     * tracing on, as `TRACE ?R` does. See r[native.header.exit-flags].
     */
    RXTRC_FLAGS rxtrc_flags;
};
/* END GENERATED structs */

/* BEGIN GENERATED pointers */
/**
 * A pointer to a `RXSTRING`.
 */
typedef RXSTRING *PRXSTRING;
/**
 * A pointer to a `CONSTRXSTRING`.
 */
typedef CONSTRXSTRING *PCONSTRXSTRING;
/**
 * A pointer to a `RXSYSEXIT`.
 */
typedef RXSYSEXIT *PRXSYSEXIT;
/**
 * A pointer to a `SHVBLOCK`.
 */
typedef SHVBLOCK *PSHVBLOCK;
/* END GENERATED pointers */

/** @{ */
/**
 * In C++, BEGIN_EXTERN_C() opens a block of declarations with C linkage and
 * END_EXTERN_C() closes it; in C both expand to nothing.
 * See r[native.header.linkage].
 */
#ifdef __cplusplus
#define BEGIN_EXTERN_C() extern "C" {
#define END_EXTERN_C() }
#else
#define BEGIN_EXTERN_C()
#define END_EXTERN_C()
#endif
/** @} */

/** @{ */
/**
 * The null object reference, the null string pointer, and two older names of
 * the constant string types. See r[native.header.linkage].
 */
#define NULLOBJECT NULL
#define NO_CSTRING NULL
#define CONSTANT_STRING CSTRING
#define CONSTANT_RXSTRING CONSTRXSTRING
/** @} */

/** @{ */
/**
 * MAKERXSTRING(r, p, l) points the RXSTRING r at the l characters at p.
 * RXSTRPTR(r) is its pointer and RXSTRLEN(r) its length, 0 when it is
 * empty. An RXSTRING is empty (RXNULLSTRING) when its pointer is null, the
 * null string (RXZEROLENSTRING) when its pointer is not null and its length
 * is 0, and valid (RXVALIDSTRING) when it holds at least one character.
 * See r[native.header.rxstring].
 */
#define MAKERXSTRING(r, p, l) ((r).strptr = (p), (r).strlength = (l))
#define RXSTRPTR(r) ((r).strptr)
#define RXNULLSTRING(r) ((r).strptr == NULL)
#define RXZEROLENSTRING(r) ((r).strptr != NULL && (r).strlength == 0)
#define RXVALIDSTRING(r) ((r).strptr != NULL && (r).strlength != 0)
#define RXSTRLEN(r) (RXNULLSTRING(r) ? (size_t)0 : (size_t)(r).strlength)
/** @} */

/* BEGIN GENERATED handlers */
/**
 * A classic subcommand handler: it takes the command, the flags word it sets to
 * report an error or a failure, and the `RXSTRING` for its return code string,
 * and answers a return code. See r[native.header.classic-handlers].
 */
typedef RexxReturnCode REXXENTRY RexxSubcomHandler(CONSTRXSTRING *, unsigned short *, RXSTRING *);
/**
 * A classic external function: it takes the name it was called by, the number
 * of its arguments, the arguments, the name of the current queue and the
 * `RXSTRING` for its result, and answers 0 where it accepts the call.
 * See r[native.header.handler-types].
 */
typedef size_t REXXENTRY RexxRoutineHandler(CSTRING, size_t, CONSTRXSTRING *, CSTRING, RXSTRING *);
/**
 * The other name of `RexxRoutineHandler`, a classic external function.
 * See r[native.header.handler-types].
 */
typedef size_t REXXENTRY RexxFunctionHandler(CSTRING, size_t, CONSTRXSTRING *, CSTRING, RXSTRING *);
/**
 * A classic exit handler: it takes the exit's function code, its subfunction
 * code and its parameter block, and answers `RXEXIT_HANDLED`,
 * `RXEXIT_NOT_HANDLED` or `RXEXIT_RAISE_ERROR`.
 * See r[native.header.handler-types].
 */
typedef int REXXENTRY RexxExitHandler(int, int, PEXIT);
/* END GENERATED handlers */

/* BEGIN GENERATED constants */
/** @{ */
/**
 * The longest queue name, in bytes. See r[native.header.classic-queues].
 */
#define MAX_QUEUE_NAME_LENGTH 250
/** @} */
/** @{ */
/**
 * The return codes of `RexxCallBack`, which never answers `RX_CB_TOOMANYP`.
 */
#define RX_CB_OK 0
#define RX_CB_BADP 1
#define RX_CB_NOTSTARTED 2
#define RX_CB_TOOMANYP 3
#define RX_CB_BADN 8
/** @} */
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
 * library, the procedure in it, a two-pointer user area or `NULL`, and `RXSUBCOM_NONDROP`
 * where only the registering process may drop it. Answers `RXSUBCOM_OK`, `RXSUBCOM_DUP`
 * where the name is already registered for that library, `RXSUBCOM_BADENTRY` where the
 * library or the procedure is `NULL`, and `RXSUBCOM_NOTINIT` where the service is
 * unreachable.
 */
RexxReturnCode REXXENTRY RexxRegisterSubcomDll(CSTRING, CSTRING, CSTRING, CSTRING, size_t);
/**
 * Registers a subcommand handler by its entry point, for this process only: the environment
 * name, the handler and a two-pointer user area or `NULL`. Answers `RXSUBCOM_OK`,
 * `RXSUBCOM_BADENTRY` where the handler is `NULL`, and `RXSUBCOM_DUP` where this process
 * already registered one under the name, compared without regard to case, which stays.
 */
RexxReturnCode REXXENTRY RexxRegisterSubcomExe(CSTRING, REXXPFN, CSTRING);
/**
 * Answers `RXSUBCOM_OK` where a subcommand handler is registered under the name for the
 * library given, setting the flag word to `RXSUBCOM_ISREG` and copying the two-pointer user
 * area where not `NULL`; `RXSUBCOM_NOTREG` where none is, the flag word then 0;
 * `RXSUBCOM_NOTINIT` where the service is unreachable. A `NULL` or empty library matches
 * any, and `NULL` also looks at this process's handlers by address, first; an empty library
 * does not.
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
 * library, 1001 (`RXSUBCOM_BADENTRY`) where the library or the procedure is `NULL`, and
 * `RXFUNC_NOTINIT` where the service is unreachable. The same name registered with another
 * library answers `RXFUNC_OK` and keeps both registrations; a call then uses the one most
 * recently registered or looked up. See r[native.loading.classic-package].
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
 * the handler name, the library, the procedure in it, a two-pointer user area or `NULL`, and
 * `RXEXIT_NONDROP` where only the registering process may drop it. Answers `RXEXIT_OK`,
 * `RXEXIT_DUP` where the name is already registered for that library, `RXEXIT_BADENTRY`
 * where the library or the procedure is `NULL`, and `RXEXIT_NOTINIT` where the service is
 * unreachable.
 */
RexxReturnCode REXXENTRY RexxRegisterExitDll(CSTRING, CSTRING, CSTRING, CSTRING, size_t);
/**
 * Registers an exit handler by its entry point, for this process only: the handler name, the
 * handler and a two-pointer user area or `NULL`. Answers `RXEXIT_OK`, `RXEXIT_BADENTRY` where
 * the handler is `NULL`, and `RXEXIT_DUP` where this process already registered one under the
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
 * given, setting the flag word to `RXEXIT_ISREG` and copying the two-pointer user area where
 * not `NULL`; `RXEXIT_NOTREG` where none is, the flag word then 0; `RXEXIT_NOTINIT` where the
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
 * where it existed already and 0 where it was created. `NULL` or `SESSION`, compared without
 * regard to case, names the session queue, which always exists, so the flag is 1. Answers
 * `RXQUEUE_OK`, `RXQUEUE_BADQNAME` for an invalid name, and `RXQUEUE_NOTINIT` where the
 * service is unreachable.
 */
RexxReturnCode REXXENTRY RexxOpenQueue(CSTRING, size_t *);
/**
 * Answers `RXQUEUE_OK` where a queue of the name, compared without regard to case, exists,
 * `RXQUEUE_NOTREG` where none does, `RXQUEUE_BADQNAME` for an invalid name, and
 * `RXQUEUE_NOTINIT` where the service is unreachable. `NULL` or `SESSION` names the session
 * queue, for which it answers `RXQUEUE_OK`.
 */
RexxReturnCode REXXENTRY RexxQueueExists(CSTRING);
/**
 * Deletes the queue of the name with the lines it holds. Answers `RXQUEUE_OK`,
 * `RXQUEUE_NOTREG` where there is no such queue, `RXQUEUE_ACCESS` where a pull waits on it,
 * `RXQUEUE_BADQNAME` for an invalid name or for `NULL` or `SESSION`, which name the session
 * queue, and `RXQUEUE_NOTINIT` where the service is unreachable.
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

/**
 * A pointer to a function of `RexxStart`'s type.
 */
typedef int (REXXENTRY *PFNREXXSTART)(size_t, CONSTRXSTRING *, CSTRING, RXSTRING *, CSTRING, int, RXSYSEXIT *, short *, RXSTRING *);
/**
 * A pointer to a function of `RexxWaitForTermination`'s type.
 */
typedef void (REXXENTRY *PFNREXXWAITFORTERMINATION)(void);
/**
 * A pointer to a function of `RexxDidRexxTerminate`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXDIDREXXTERMINATE)(void);
/**
 * A pointer to a function of `RexxShutDownAPI`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXSHUTDOWNAPI)(void);
/**
 * A pointer to a function of `RexxTranslateProgram`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXTRANSLATEPROGRAM)(CSTRING, CSTRING, RXSYSEXIT *);
/**
 * A pointer to a function of `RexxTranslateInstoreProgram`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXTRANSLATEINSTOREPROGRAM)(CSTRING, CONSTRXSTRING *, RXSTRING *);
/**
 * A pointer to a function of `RexxGetVersionInformation`'s type.
 */
typedef char *(REXXENTRY *PFNGETVERSIONINFORMATION)(void);
/**
 * A pointer to a function of `RexxRegisterSubcomDll`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERSUBCOMDLL)(CSTRING, CSTRING, CSTRING, char *, size_t);
/**
 * A pointer to a function of `RexxRegisterSubcomExe`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERSUBCOMEXE)(CSTRING, REXXPFN, char *);
/**
 * A pointer to a function of `RexxQuerySubcom`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYSUBCOM)(CSTRING, CSTRING, unsigned short *, char *);
/**
 * A pointer to a function of `RexxDeregisterSubcom`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXDEREGISTERSUBCOM)(CSTRING, CSTRING);
/**
 * A pointer to a function of `RexxVariablePool`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXVARIABLEPOOL)(SHVBLOCK *);
/**
 * A pointer to a function of `RexxCallBack`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXCALLBACK)(CSTRING, size_t, CONSTRXSTRING *, short *, RXSTRING *);
/**
 * A pointer to a function of `RexxRegisterFunctionDll`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERFUNCTIONDLL)(CSTRING, CSTRING, CSTRING);
/**
 * A pointer to a function of `RexxRegisterFunctionExe`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTERFUNCTIONEXE)(CSTRING, REXXPFN);
/**
 * A pointer to a function of `RexxDeregisterFunction`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXDEREGISTERFUNCTION)(CSTRING);
/**
 * A pointer to a function of `RexxQueryFunction`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYFUNCTION)(CSTRING);
/**
 * A pointer to a function of `RexxRegisterExitDll`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTEREXITDLL)(CSTRING, CSTRING, CSTRING, char *, size_t);
/**
 * A pointer to a function of `RexxRegisterExitExe`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXREGISTEREXITEXE)(CSTRING, REXXPFN, char *);
/**
 * A pointer to a function of `RexxDeregisterExit`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXDEREGISTEREXIT)(CSTRING, CSTRING);
/**
 * A pointer to a function of `RexxQueryExit`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYEXIT)(CSTRING, CSTRING, unsigned short *, char *);
/**
 * A pointer to a function of `RexxSetHalt`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXSETHALT)(process_id_t, thread_id_t);
/**
 * A pointer to a function of `RexxSetTrace`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXSETTRACE)(process_id_t, thread_id_t);
/**
 * A pointer to a function of `RexxResetTrace`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXRESETTRACE)(process_id_t, thread_id_t);
/**
 * A pointer to a function of `RexxAddMacro`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXADDMACRO)(CSTRING, CSTRING, size_t);
/**
 * A pointer to a function of `RexxDropMacro`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXDROPMACRO)(CSTRING);
/**
 * A pointer to a function of `RexxSaveMacroSpace`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXSAVEMACROSPACE)(size_t, CSTRING *, CSTRING);
/**
 * A pointer to a function of `RexxLoadMacroSpace`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXLOADMACROSPACE)(size_t, CSTRING *, CSTRING);
/**
 * A pointer to a function of `RexxQueryMacro`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYMACRO)(CSTRING, unsigned short *);
/**
 * A pointer to a function of `RexxReorderMacro`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXREORDERMACRO)(CSTRING, size_t);
/**
 * A pointer to a function of `RexxClearMacroSpace`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXCLEARMACROSPACE)(void);
/**
 * A pointer to a function of `RexxCreateQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXCREATEQUEUE)(char *, size_t, CSTRING, size_t);
/**
 * A pointer to a function of `RexxOpenQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXOPENQUEUE)(CSTRING, size_t);
/**
 * A pointer to a function of `RexxQueueExists`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXQUEUEEXISTS)(CSTRING);
/**
 * A pointer to a function of `RexxDeleteQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXDELETEQUEUE)(CSTRING);
/**
 * A pointer to a function of `RexxQueryQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXQUERYQUEUE)(CSTRING, size_t *);
/**
 * A pointer to a function of `RexxAddQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXADDQUEUE)(CSTRING, CONSTRXSTRING *, size_t);
/**
 * A pointer to a function of `RexxPullFromQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXPULLFROMQUEUE)(CSTRING, RXSTRING *, RexxQueueTime *, size_t);
/**
 * A pointer to a function of `RexxClearQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXCLEARQUEUE)(CSTRING);
/**
 * A pointer to a function of `RexxAllocateMemory`'s type.
 */
typedef void *(REXXENTRY *PFNREXXALLOCATEMEMORY)(size_t);
/**
 * A pointer to a function of `RexxFreeMemory`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXFREEMEMORY)(void *);

/**
 * The other name of `RexxStart`.
 */
#define REXXSTART RexxStart
/**
 * The other name of `RexxWaitForTermination`.
 */
#define REXXWAITFORTERMINATION RexxWaitForTermination
/**
 * The other name of `RexxDidRexxTerminate`.
 */
#define REXXDIDREXXTERMINATE RexxDidRexxTerminate
/**
 * The other name of `RexxShutDownAPI`.
 */
#define REXXSHUTDOWNAPI RexxShutDownAPI
/**
 * The other name of `RexxTranslateProgram`.
 */
#define REXXTRANSLATEPROGRAM RexxTranslateProgram
/**
 * The other name of `RexxTranslateInstoreProgram`.
 */
#define REXXTRANSLATEINSTOREPROGRAM RexxTranslateInstoreProgram
/**
 * The other name of `RexxGetVersionInformation`.
 */
#define REXXGETVERSIONINFORMATON RexxGetVersionInformation
/**
 * The other name of `RexxRegisterSubcomDll`.
 */
#define REXXREGISTERSUBCOMDLL RexxRegisterSubcomDll
/**
 * The other name of `RexxRegisterSubcomExe`.
 */
#define REXXREGISTERSUBCOMEXE RexxRegisterSubcomExe
/**
 * The other name of `RexxQuerySubcom`.
 */
#define REXXQUERYSUBCOM RexxQuerySubcom
/**
 * The other name of `RexxDeregisterSubcom`.
 */
#define REXXDEREGISTERSUBCOM RexxDeregisterSubcom
/**
 * The other name of `RexxVariablePool`.
 */
#define REXXVARIABLEPOOL RexxVariablePool
/**
 * The other name of `RexxCallBack`.
 */
#define REXXCALLBACK RexxCallBack
/**
 * The other name of `RexxRegisterFunctionDll`.
 */
#define REXXREGISTERFUNCTIONDLL RexxRegisterFunctionDll
/**
 * The other name of `RexxRegisterFunctionExe`.
 */
#define REXXREGISTERFUNCTIONEXE RexxRegisterFunctionExe
/**
 * The other name of `RexxDeregisterFunction`.
 */
#define REXXDEREGISTERFUNCTION RexxDeregisterFunction
/**
 * The other name of `RexxQueryFunction`.
 */
#define REXXQUERYFUNCTION RexxQueryFunction
/**
 * The other name of `RexxRegisterExitDll`.
 */
#define REXXREGISTEREXITDLL RexxRegisterExitDll
/**
 * The other name of `RexxRegisterExitExe`.
 */
#define REXXREGISTEREXITEXE RexxRegisterExitExe
/**
 * The other name of `RexxDeregisterExit`.
 */
#define REXXDEREGISTEREXIT RexxDeregisterExit
/**
 * The other name of `RexxQueryExit`.
 */
#define REXXQUERYEXIT RexxQueryExit
/**
 * The other name of `RexxSetHalt`.
 */
#define REXXSETHALT RexxSetHalt
/**
 * The other name of `RexxSetTrace`.
 */
#define REXXSETTRACE RexxSetTrace
/**
 * The other name of `RexxResetTrace`.
 */
#define REXXRESETTRACE RexxResetTrace
/**
 * The other name of `RexxAddMacro`.
 */
#define REXXADDMACRO RexxAddMacro
/**
 * The other name of `RexxDropMacro`.
 */
#define REXXDROPMACRO RexxDropMacro
/**
 * The other name of `RexxSaveMacroSpace`.
 */
#define REXXSAVEMACROSPACE RexxSaveMacroSpace
/**
 * The other name of `RexxLoadMacroSpace`.
 */
#define REXXLOADMACROSPACE RexxLoadMacroSpace
/**
 * The other name of `RexxQueryMacro`.
 */
#define REXXQUERYMACRO RexxQueryMacro
/**
 * The other name of `RexxReorderMacro`.
 */
#define REXXREORDERMACRO RexxReorderMacro
/**
 * The other name of `RexxClearMacroSpace`.
 */
#define REXXCLEARMACROSPACE RexxClearMacroSpace
/* END GENERATED exports */

#ifdef __cplusplus
}
#endif

/* The exports whose signatures name a type of this platform's. */
#include "rexxplatformapis.h"

#endif
