/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/**
 * @file
 * The object-oriented Rexx programming interface: the context structures an
 * extension or an embedding program receives, the tables of functions each
 * context reaches, the structures those functions take, the interface
 * versions, value codes and option names, and the function that creates an
 * interpreter instance.
 */

/*
 * Each section between a BEGIN GENERATED and an END GENERATED line is written
 * from correxxt's Rust definitions by src/api/src/header.rs:
 * change those, then run the headers_are_current test of correxxt-api with
 * REXX_HEADERS_REFRESH=1. The rest of this file is written by hand.
 */

#ifndef CORREXXT_OOREXXAPI_H
#define CORREXXT_OOREXXAPI_H

#include "rexx.h"
#include "oorexxerrors.h"

#ifdef __cplusplus
extern "C" {
#endif

/* BEGIN GENERATED contexts */
#ifdef __cplusplus
struct RexxInstance_;
/**
 * The context `struct RexxInstance_` by its type name.
 */
typedef RexxInstance_ RexxInstance;
struct RexxThreadContext_;
/**
 * The context `struct RexxThreadContext_` by its type name.
 */
typedef RexxThreadContext_ RexxThreadContext;
struct RexxMethodContext_;
/**
 * The context `struct RexxMethodContext_` by its type name.
 */
typedef RexxMethodContext_ RexxMethodContext;
struct RexxCallContext_;
/**
 * The context `struct RexxCallContext_` by its type name.
 */
typedef RexxCallContext_ RexxCallContext;
struct RexxExitContext_;
/**
 * The context `struct RexxExitContext_` by its type name.
 */
typedef RexxExitContext_ RexxExitContext;
struct RexxIORedirectorContext_;
/**
 * The context `struct RexxIORedirectorContext_` by its type name.
 */
typedef RexxIORedirectorContext_ RexxIORedirectorContext;
#else
/**
 * In C, a pointer to the constant context `struct RexxInstance_`.
 */
typedef const struct RexxInstance_ *RexxInstance;
/**
 * In C, a pointer to the constant context `struct RexxThreadContext_`.
 */
typedef const struct RexxThreadContext_ *RexxThreadContext;
/**
 * In C, a pointer to the constant context `struct RexxMethodContext_`.
 */
typedef const struct RexxMethodContext_ *RexxMethodContext;
/**
 * In C, a pointer to the constant context `struct RexxCallContext_`.
 */
typedef const struct RexxCallContext_ *RexxCallContext;
/**
 * In C, a pointer to the constant context `struct RexxExitContext_`.
 */
typedef const struct RexxExitContext_ *RexxExitContext;
/**
 * In C, a pointer to the constant context `struct RexxIORedirectorContext_`.
 */
typedef const struct RexxIORedirectorContext_ *RexxIORedirectorContext;
#endif
/* END GENERATED contexts */

/**
 * A pointer to the hook a package runs when it is loaded, which takes the
 * thread context. See r[native.header.handler-types].
 */
typedef void (RexxEntry *RexxPackageLoader)(RexxThreadContext *);
/**
 * A pointer to the hook a package runs when it is unloaded, which takes the
 * thread context. See r[native.header.handler-types].
 */
typedef void (RexxEntry *RexxPackageUnloader)(RexxThreadContext *);

/* BEGIN GENERATED handlers */
/**
 * An exit handler that takes the exit context before the function code, the
 * subfunction code and the parameter block, and answers as a
 * `RexxExitHandler` does. See r[native.header.handler-types].
 */
typedef int REXXENTRY RexxContextExitHandler(RexxExitContext *, int, int, PEXIT);
/**
 * A command handler: it takes the exit context, the name of the environment
 * and the command, and answers the command's result object.
 * See r[native.header.handler-types].
 */
typedef RexxObjectPtr REXXENTRY RexxContextCommandHandler(RexxExitContext *, RexxStringObject, RexxStringObject);
/**
 * A command handler of type `REDIRECTING_COMMAND_ENVIRONMENT`: it takes the
 * exit context, the name of the environment, the command and the redirector
 * context, and answers the command's result object.
 * See r[native.header.handler-types].
 */
typedef RexxObjectPtr REXXENTRY RexxRedirectingCommandHandler(RexxExitContext *, RexxStringObject, RexxStringObject, RexxIORedirectorContext *);
/* END GENERATED handlers */

/* BEGIN GENERATED structs */
/**
 * The struct `_ValueDescriptor` by its type name; see its definition.
 */
typedef struct _ValueDescriptor ValueDescriptor;
/**
 * The struct `_RexxContextExit` by its type name; see its definition.
 */
typedef struct _RexxContextExit RexxContextExit;
/**
 * The struct `_RexxRoutineEntry` by its type name; see its definition.
 */
typedef struct _RexxRoutineEntry RexxRoutineEntry;
/**
 * The struct `_RexxMethodEntry` by its type name; see its definition.
 */
typedef struct _RexxMethodEntry RexxMethodEntry;
/**
 * The struct `_RexxPackageEntry` by its type name; see its definition.
 */
typedef struct _RexxPackageEntry RexxPackageEntry;

/**
 * The type code, flags, and stored value of a native argument or result.
 * See r[native.header.descriptors].
 */
struct _ValueDescriptor {
    /**
     * The value, in the union member that the type code names. The interpreter fills
     * an argument's before the call, and the entry writes its result into element 0.
     * See r[native.header.descriptors].
     */
    union {
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_ARGLIST`.
         */
        RexxArrayObject value_ARGLIST;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_NAME`.
         */
        CSTRING value_NAME;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_SCOPE`.
         */
        RexxObjectPtr value_SCOPE;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_CSELF`.
         */
        POINTER value_CSELF;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OSELF`.
         */
        RexxClassObject value_OSELF;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_SUPER`.
         */
        RexxClassObject value_SUPER;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_RexxObjectPtr`.
         */
        RexxObjectPtr value_RexxObjectPtr;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_RexxClassObject`.
         */
        RexxClassObject value_RexxClassObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_int`.
         */
        int value_int;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_wholenumber_t`.
         */
        wholenumber_t value_wholenumber_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_stringsize_t`.
         */
        stringsize_t value_stringsize_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_logical_t`.
         */
        logical_t value_logical_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_double`.
         */
        double value_double;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_CSTRING`.
         */
        CSTRING value_CSTRING;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_POINTER`.
         */
        POINTER value_POINTER;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_RexxStringObject`.
         */
        RexxStringObject value_RexxStringObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_float`.
         */
        float value_float;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_int8_t`.
         */
        int8_t value_int8_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_int16_t`.
         */
        int16_t value_int16_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_int32_t`.
         */
        int32_t value_int32_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE___int32_t`.
         */
        int32_t value___int32_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_int64_t`.
         */
        int64_t value_int64_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE___int64_t`.
         */
        int64_t value___int64_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_uint8_t`.
         */
        uint8_t value_uint8_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_uint16_t`.
         */
        uint16_t value_uint16_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_uint32_t`.
         */
        uint32_t value_uint32_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE___uint32_t`.
         */
        uint32_t value___uint32_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_uint64_t`.
         */
        uint64_t value_uint64_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE___uint64_t`.
         */
        uint64_t value___uint64_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_intptr_t`.
         */
        intptr_t value_intptr_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_uintptr_t`.
         */
        uintptr_t value_uintptr_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE___uintptr_t`.
         */
        uintptr_t value___uintptr_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_size_t`.
         */
        size_t value_size_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_ssize_t`.
         */
        ssize_t value_ssize_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_RexxArrayObject`.
         */
        RexxArrayObject value_RexxArrayObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_RexxStemObject`.
         */
        RexxStemObject value_RexxStemObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_POINTERSTRING`.
         */
        POINTER value_POINTERSTRING;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_RexxMutableBufferObject`.
         */
        RexxMutableBufferObject value_RexxMutableBufferObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_RexxVariableReferenceObject`.
         */
        RexxVariableReferenceObject value_RexxVariableReferenceObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_positive_wholenumber_t`.
         */
        wholenumber_t value_positive_wholenumber_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_nonnegative_wholenumber_t`.
         */
        wholenumber_t value_nonnegative_wholenumber_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_RexxObjectPtr`.
         */
        RexxObjectPtr value_OPTIONAL_RexxObjectPtr;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_int`.
         */
        int value_OPTIONAL_int;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_wholenumber_t`.
         */
        wholenumber_t value_OPTIONAL_wholenumber_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_stringsize_t`.
         */
        stringsize_t value_OPTIONAL_stringsize_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_logical_t`.
         */
        logical_t value_OPTIONAL_logical_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_double`.
         */
        double value_OPTIONAL_double;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_CSTRING`.
         */
        CSTRING value_OPTIONAL_CSTRING;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_RexxClassObject`.
         */
        RexxClassObject value_OPTIONAL_RexxClassObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_POINTER`.
         */
        POINTER value_OPTIONAL_POINTER;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_RexxStringObject`.
         */
        RexxStringObject value_OPTIONAL_RexxStringObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_float`.
         */
        float value_OPTIONAL_float;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_int8_t`.
         */
        int8_t value_OPTIONAL_int8_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_int16_t`.
         */
        int16_t value_OPTIONAL_int16_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_int32_t`.
         */
        int32_t value_OPTIONAL_int32_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_int64_t`.
         */
        int64_t value_OPTIONAL_int64_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_uint8_t`.
         */
        uint8_t value_OPTIONAL_uint8_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_uint16_t`.
         */
        uint16_t value_OPTIONAL_uint16_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_uint32_t`.
         */
        uint32_t value_OPTIONAL_uint32_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_uint64_t`.
         */
        uint64_t value_OPTIONAL_uint64_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_intptr_t`.
         */
        intptr_t value_OPTIONAL_intptr_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_uintptr_t`.
         */
        uintptr_t value_OPTIONAL_uintptr_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_ssize_t`.
         */
        ssize_t value_OPTIONAL_ssize_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_size_t`.
         */
        size_t value_OPTIONAL_size_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_RexxArrayObject`.
         */
        RexxArrayObject value_OPTIONAL_RexxArrayObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_RexxStemObject`.
         */
        RexxStemObject value_OPTIONAL_RexxStemObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_POINTERSTRING`.
         */
        POINTER value_OPTIONAL_POINTERSTRING;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_RexxMutableBufferObject`.
         */
        RexxMutableBufferObject value_OPTIONAL_RexxMutableBufferObject;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_positive_wholenumber_t`.
         */
        wholenumber_t value_OPTIONAL_positive_wholenumber_t;
        /**
         * The value of a descriptor whose `type` is
         * `REXX_VALUE_OPTIONAL_nonnegative_wholenumber_t`.
         */
        wholenumber_t value_OPTIONAL_nonnegative_wholenumber_t;
    } value;
    /**
     * The value code of the member `value` holds, which whoever stores the value sets
     * with it.
     */
    uint16_t type;
    /**
     * The flags the interpreter sets before the call: `ARGUMENT_EXISTS` where the
     * argument was given, and `SPECIAL_ARGUMENT` too for a special parameter. See
     * r[native.header.entry-constants].
     */
    uint16_t flags;
#ifdef __cplusplus
    /**
     * The value in `value_RexxObjectPtr`, whatever `type` holds.
     */
    operator RexxObjectPtr() { return value.value_RexxObjectPtr; }
    /**
     * The value in `value_RexxStringObject`, whatever `type` holds.
     */
    operator RexxStringObject() { return value.value_RexxStringObject; }
    /**
     * The value in `value_RexxArrayObject`, whatever `type` holds.
     */
    operator RexxArrayObject() { return value.value_RexxArrayObject; }
    /**
     * The value in `value_RexxStemObject`, whatever `type` holds.
     */
    operator RexxStemObject() { return value.value_RexxStemObject; }
    /**
     * The value in `value_RexxMutableBufferObject`, whatever `type` holds.
     */
    operator RexxMutableBufferObject() { return value.value_RexxMutableBufferObject; }
    /**
     * The value in `value_CSTRING`, whatever `type` holds.
     */
    operator CSTRING() { return value.value_CSTRING; }
    /**
     * The value in `value_POINTER`, whatever `type` holds.
     */
    operator POINTER() { return value.value_POINTER; }
    /**
     * The value in `value_wholenumber_t`, whatever `type` holds.
     */
    operator wholenumber_t() { return value.value_wholenumber_t; }
    /**
     * The value in `value_stringsize_t`, whatever `type` holds.
     */
    operator stringsize_t() { return value.value_stringsize_t; }
    /**
     * The value in `value_float`, whatever `type` holds.
     */
    operator float() { return value.value_float; }
    /**
     * The value in `value_double`, whatever `type` holds.
     */
    operator double() { return value.value_double; }
    /**
     * Stores the value in `value_RexxObjectPtr` and sets `type` to
     * `REXX_VALUE_RexxObjectPtr`.
     */
    void operator=(RexxObjectPtr v) { type = 11; value.value_RexxObjectPtr = v; }
    /**
     * Stores the value in `value_RexxStringObject` and sets `type` to
     * `REXX_VALUE_RexxStringObject`.
     */
    void operator=(RexxStringObject v) { type = 17; value.value_RexxStringObject = v; }
    /**
     * Stores the value in `value_RexxArrayObject` and sets `type` to
     * `REXX_VALUE_RexxArrayObject`.
     */
    void operator=(RexxArrayObject v) { type = 31; value.value_RexxArrayObject = v; }
    /**
     * Stores the value in `value_RexxStemObject` and sets `type` to
     * `REXX_VALUE_RexxStemObject`.
     */
    void operator=(RexxStemObject v) { type = 32; value.value_RexxStemObject = v; }
    /**
     * Stores the value in `value_RexxMutableBufferObject` and sets `type` to
     * `REXX_VALUE_RexxMutableBufferObject`.
     */
    void operator=(RexxMutableBufferObject v) { type = 37; value.value_RexxMutableBufferObject = v; }
    /**
     * Stores the value in `value_CSTRING` and sets `type` to
     * `REXX_VALUE_CSTRING`.
     */
    void operator=(CSTRING v) { type = 15; value.value_CSTRING = v; }
    /**
     * Stores the value in `value_POINTER` and sets `type` to
     * `REXX_VALUE_POINTER`.
     */
    void operator=(POINTER v) { type = 16; value.value_POINTER = v; }
    /**
     * Stores the value in `value_wholenumber_t` and sets `type` to
     * `REXX_VALUE_wholenumber_t`.
     */
    void operator=(wholenumber_t v) { type = 13; value.value_wholenumber_t = v; }
    /**
     * Stores the value in `value_float` and sets `type` to
     * `REXX_VALUE_float`.
     */
    void operator=(float v) { type = 19; value.value_float = v; }
    /**
     * Stores the value in `value_double` and sets `type` to
     * `REXX_VALUE_double`.
     */
    void operator=(double v) { type = 14; value.value_double = v; }
#endif
};

/**
 * The condition fields written by `DecodeConditionInfo`, with text in object handles.
 */
typedef struct {
    /**
     * For SYNTAX, the error number from the CODE entry as its major number times 1000
     * plus its minor number; 0 for any other condition.
     */
    wholenumber_t code;
    /**
     * For SYNTAX, the error's major number. For any other condition, the RC entry
     * where it is a whole number, else 0.
     */
    wholenumber_t rc;
    /**
     * The line number from the POSITION entry, or 0 where it has none.
     */
    size_t position;
    /**
     * The CONDITION entry, the condition's name, or null where the object has none.
     */
    RexxStringObject conditionName;
    /**
     * The MESSAGE entry, or null where the object has none.
     */
    RexxStringObject message;
    /**
     * The ERRORTEXT entry, or null where the object has none.
     */
    RexxStringObject errortext;
    /**
     * The PROGRAM entry, or null where the object has none.
     */
    RexxStringObject program;
    /**
     * The DESCRIPTION entry where it is a String, else null. See
     * r[native.calls.deviation.173].
     */
    RexxStringObject description;
    /**
     * The ADDITIONAL entry where it is an Array, else null.
     */
    RexxArrayObject additional;
} RexxCondition;

/**
 * A system exit callback and the exit code it serves.
 */
struct _RexxContextExit {
    /**
     * The context exit handler the interpreter calls for this exit code. A null
     * handler installs nothing.
     */
    RexxContextExitHandler *handler;
    /**
     * The function code of the exit the handler serves, such as `RXFNC` or `RXSIO`.
     * The entry whose code is `RXENDLST` ends the list.
     */
    int sysexit_code;
};

/**
 * A row of a native package routine table. See r[native.header.tables].
 */
struct _RexxRoutineEntry {
    /**
     * The row's style, `ROUTINE_TYPED_STYLE` or `ROUTINE_CLASSIC_STYLE`; 0 ends the
     * table. See r[native.header.entry-constants].
     */
    int style;
    /**
     * Reserved. The table macros write 0 and the interpreter does not read it.
     */
    int reserved1;
    /**
     * The NUL-terminated name the routine is found by. See r[native.header.tables].
     */
    const char *name;
    /**
     * The function the interpreter calls: an entry a `RexxRoutine<N>` declaration
     * defines for the typed style, a `RexxRoutineHandler` for the classic one.
     */
    void *entryPoint;
    /**
     * Reserved. The table macros write 0 and the interpreter does not read it.
     */
    int reserved2;
    /**
     * Reserved. The table macros write 0 and the interpreter does not read it.
     */
    int reserved3;
};

/**
 * A row of a native package method table. See r[native.header.tables].
 */
struct _RexxMethodEntry {
    /**
     * The row's style, `METHOD_TYPED_STYLE`; 0 ends the table. See
     * r[native.header.entry-constants].
     */
    int style;
    /**
     * Reserved. The table macros write 0 and the interpreter does not read it.
     */
    int reserved1;
    /**
     * The NUL-terminated name the method is found by. See r[native.header.tables].
     */
    const char *name;
    /**
     * The function the interpreter calls, an entry a `RexxMethod<N>` declaration
     * defines.
     */
    void *entryPoint;
    /**
     * Reserved. The table macros write 0 and the interpreter does not read it.
     */
    int reserved2;
    /**
     * Reserved. The table macros write 0 and the interpreter does not read it.
     */
    int reserved3;
};

/**
 * The descriptor a native library returns from `RexxGetPackage`.
 * See r[native.header.package].
 */
struct _RexxPackageEntry {
    /**
     * The size of `RexxPackageEntry` in bytes, which `STANDARD_PACKAGE_HEADER` writes.
     * The interpreter does not read it. See r[native.header.package].
     */
    int size;
    /**
     * The package interface number, `REXX_PACKAGE_API_NO`, which
     * `STANDARD_PACKAGE_HEADER` writes. The interpreter does not read it. See
     * r[native.header.package].
     */
    int apiVersion;
    /**
     * The oldest interpreter version the package works with, such as
     * `REXX_INTERPRETER_5_0_0`, or 0 for any. A newer one than the running interpreter
     * refuses the load. See r[native.loading.version].
     */
    int requiredVersion;
    /**
     * The package's NUL-terminated name, set by the library.
     */
    const char *packageName;
    /**
     * The package's NUL-terminated version, or NULL (`NO_VERSION_YET`) for none. See
     * r[native.header.package].
     */
    const char *packageVersion;
    /**
     * The hook the interpreter runs with a thread context when it first loads the
     * library, or NULL for none. See r[native.loading.once].
     */
    RexxPackageLoader loader;
    /**
     * The hook the interpreter runs when the last instance of the process is
     * terminated, or NULL for none. See r[native.loading.unload].
     */
    RexxPackageUnloader unloader;
    /**
     * The routine table, ending with a row of all zeros, or NULL for none. See
     * r[native.header.tables].
     */
    RexxRoutineEntry *routines;
    /**
     * The method table, ending with a row of all zeros, or NULL for none. See
     * r[native.header.tables].
     */
    RexxMethodEntry *methods;
};

/**
 * `RexxContextEnvironment`: a command environment's handler and name, an
 * entry of the `DIRECT_ENVIRONMENTS` option.
 */
typedef struct {
    /**
     * The handler the interpreter calls for each command sent to the environment. A
     * null handler ends the list.
     */
    RexxContextCommandHandler *handler;
    /**
     * The NUL-terminated name ADDRESS reaches the environment by. A null name ends the
     * list.
     */
    const char *name;
} RexxContextEnvironment;

/**
 * `RexxRedirectingEnvironment`: a redirecting command environment's
 * handler and name, an entry of the `REDIRECTING_ENVIRONMENTS` option.
 */
typedef struct {
    /**
     * The handler the interpreter calls for each command sent to the environment, with
     * the redirector context for its input and output. A null handler ends the list.
     */
    RexxRedirectingCommandHandler *handler;
    /**
     * The NUL-terminated name ADDRESS reaches the environment by. A null name ends the
     * list.
     */
    const char *name;
} RexxRedirectingEnvironment;

/**
 * `RexxRegisteredEnvironment`: the name a subcommand handler is
 * registered under and the environment name it serves, an entry of the
 * `REGISTERED_ENVIRONMENTS` option.
 */
typedef struct {
    /**
     * The NUL-terminated name a subcommand handler was registered under with
     * `RexxRegisterSubcomExe` or `RexxRegisterSubcomDll`. A null name ends the list.
     */
    const char *registeredName;
    /**
     * The NUL-terminated environment name whose commands go to that handler, compared
     * without regard to case. A null name ends the list.
     */
    const char *name;
} RexxRegisteredEnvironment;

/**
 * `RexxLibraryPackage`: a package's name and its table, the value of the
 * `REGISTER_LIBRARY` option.
 */
typedef struct {
    /**
     * The NUL-terminated library name the package is registered under, which a later
     * load of that name finds.
     */
    const char *registeredName;
    /**
     * The package entry, as `RexxGetPackage` would answer it for a library on disk.
     */
    RexxPackageEntry *table;
} RexxLibraryPackage;

/**
 * `RexxOption`: one option of a new interpreter instance, its name and a
 * value of the type the name implies.
 */
typedef struct {
    /**
     * The option's name, such as `APPLICATION_DATA`; a null name ends the list. The
     * interpreter stops reading the list at a name it does not know.
     */
    const char *optionName;
    /**
     * The option's value, set by the caller. The interpreter reads it as a pointer,
     * whatever its type code says.
     */
    ValueDescriptor option;
} RexxOption;
/* END GENERATED structs */

/* BEGIN GENERATED tables */
/**
 * The functions of an interpreter instance, which a `RexxInstance` reaches through
 * its `functions` field and its C++ methods. See r[native.threads.instance].
 */
typedef struct {
    /**
     * Holds the version of this table that the interpreter provides,
     * `INSTANCE_INTERFACE_VERSION`. See r[native.header.versions].
     */
    wholenumber_t interfaceVersion;
    /**
     * Ends the interpreter instance and returns once it has ended. It does nothing when called
     * from a thread running a native call of that interpreter, or for an interpreter that no
     * embedding program created. A thread still attached afterwards has each later callback
     * refused. See r[native.threads.end.deviation.176].
     */
    void (RexxEntry *Terminate)(RexxInstance *);
    /**
     * Stores through the pointer a thread context for the calling thread, attached as an
     * activity of its own or, in a native call, that call's, and answers `true`. Answers
     * `false`, storing `NULL`, where the interpreter refuses. See r[native.threads.attach].
     */
    logical_t (RexxEntry *AttachThread)(RexxInstance *, RexxThreadContext **);
    /**
     * Answers the version of the interpreter, `REXX_CURRENT_INTERPRETER_VERSION`, in the
     * form `0x00xxyyzz`. See r[native.header.versions].
     */
    size_t (RexxEntry *InterpreterVersion)(RexxInstance *);
    /**
     * Answers the language level the interpreter implements, `REXX_CURRENT_LANGUAGE_LEVEL`,
     * in the form `0x0000mmnn`. See r[native.header.versions].
     */
    size_t (RexxEntry *LanguageLevel)(RexxInstance *);
    /**
     * Asks every activity of the interpreter that is running a message to halt, taking the
     * HALT condition at its next clause. An attached thread running no message is not asked,
     * and the next message it sends runs unhalted. It may be called from any thread, and does
     * nothing once the interpreter has ended. See r[native.threads.halt].
     */
    void (RexxEntry *Halt)(RexxInstance *);
    /**
     * Turns the external trace of every activity of the interpreter that runs Rexx code on
     * (`true`) or off (`false`). It may be called from any thread, and does nothing once the
     * interpreter has ended. See r[native.threads.trace].
     */
    void (RexxEntry *SetTrace)(RexxInstance *, logical_t);
    /**
     * Makes the handler, of type `DIRECT_COMMAND_ENVIRONMENT` or
     * `REDIRECTING_COMMAND_ENVIRONMENT`, run the commands sent to the environment name, in any
     * case, in place of the one it had. Any other type, a null name or a null handler
     * registers nothing. See r[native.handlers.add].
     */
    void (RexxEntry *AddCommandEnvironment)(RexxInstance *, const char *, REXXPFN, int);
    /**
     * Adds the handler as `AddCommandEnvironment` does, but over the one in use under the
     * name, which `.CommandHandler~deregister` uncovers again. Answers `true` where it was
     * added, and `false` otherwise. See r[native.handlers.add].
     */
    logical_t (RexxEntry *StackCommandEnvironment)(RexxInstance *, const char *, REXXPFN, int);
} RexxInstanceInterface;

/**
 * The functions every context offers, which a `RexxThreadContext` reaches through its
 * `functions` field and its C++ methods. The method, call and exit contexts have C++
 * methods of the same names, which forward to their `threadContext`, for all but
 * `DetachThread`, `HaltThread` and `SetThreadTrace`; their `DisplayCondition` answers
 * a `logical_t`. See r[native.header.context-methods].
 */
typedef struct {
    /**
     * Holds the version of this table that the interpreter provides,
     * `THREAD_INTERFACE_VERSION`. See r[native.header.versions].
     */
    wholenumber_t interfaceVersion;
    /**
     * Undoes one `AttachThread` of the calling thread. The last one ends the thread's activity
     * and releases the references it made. Through an attached thread's context from another
     * thread it does nothing; through a native call's context from another thread it does
     * nothing, and that call raises 98.983 once it returns. See r[native.threads.attach],
     * r[native.threads.attach.deviation.177] and r[native.threads.context.deviation.19].
     */
    void (RexxEntry *DetachThread)(RexxThreadContext *);
    /**
     * Asks only the activity of this thread context to halt, at its next clause. Called
     * through an attached thread's context from another thread, it does nothing.
     * See r[native.threads.halt].
     */
    void (RexxEntry *HaltThread)(RexxThreadContext *);
    /**
     * Turns the external trace of this thread context's activity on (`true`) or off
     * (`false`), from the clause after the one that made the call.
     * See r[native.threads.trace].
     */
    void (RexxEntry *SetThreadTrace)(RexxThreadContext *, logical_t);
    /**
     * Holds the object until `ReleaseGlobalReference` releases it, so that its handle stays
     * valid in later native calls, and answers that handle, or `NULLOBJECT` where the handle
     * names no object. Each request adds a hold: an object requested twice answers the same
     * handle and stays held until it has been released twice.
     */
    RexxObjectPtr (RexxEntry *RequestGlobalReference)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Releases one hold that `RequestGlobalReference` took; once each request has been
     * released, the object can be collected when nothing else holds it. The handle still
     * names the object until it is collected. A handle that names no global reference is
     * ignored.
     */
    void (RexxEntry *ReleaseGlobalReference)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Drops the local reference that keeps the object alive, so that it can be collected once
     * nothing else holds it. The handle still names the object until it is collected. On an
     * attached thread's context it also drops the copies made for the object, so an address
     * that `StringData`, `ObjectToStringValue` or `BufferStringData` answered for it is no
     * longer valid.
     */
    void (RexxEntry *ReleaseLocalReference)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, and answers its result, or `NULLOBJECT`
     * where there is none or a condition was raised or thrown. A null array, or an object that
     * is not an `Array`, sends nothing and answers `NULLOBJECT` with no condition. See
     * r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr (RexxEntry *SendMessage)(RexxThreadContext *, RexxObjectPtr, CSTRING, RexxArrayObject);
    /**
     * Sends the message named by the string, in any case, to the object with no arguments and
     * answers its result, or `NULLOBJECT` where there is none or a condition was raised or
     * thrown. See r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr (RexxEntry *SendMessage0)(RexxThreadContext *, RexxObjectPtr, CSTRING);
    /**
     * Sends the message named by the string, in any case, to the object with one argument,
     * omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where there is
     * none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr (RexxEntry *SendMessage1)(RexxThreadContext *, RexxObjectPtr, CSTRING, RexxObjectPtr);
    /**
     * Sends the message named by the string, in any case, to the object with two arguments,
     * each omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr (RexxEntry *SendMessage2)(RexxThreadContext *, RexxObjectPtr, CSTRING, RexxObjectPtr, RexxObjectPtr);
    /**
     * Answers the directory that `.local` names.
     */
    RexxDirectoryObject (RexxEntry *GetLocalEnvironment)(RexxThreadContext *);
    /**
     * Answers the directory that `.environment` names.
     */
    RexxDirectoryObject (RexxEntry *GetGlobalEnvironment)(RexxThreadContext *);
    /**
     * Answers whether the object is an instance of the class, as the built-in `isInstanceOf`
     * method decides (an override does not run), and `false` where the handle names no object.
     * A handle that is not a class answers `false` and holds error 88.914, which the caller
     * gets when the call returns. See r[native.threads.members].
     */
    logical_t (RexxEntry *IsInstanceOf)(RexxThreadContext *, RexxObjectPtr, RexxClassObject);
    /**
     * Answers whether the object is an instance of the class that the name names, found as
     * `FindClass` finds it, and `false` where the name names no class.
     * See r[native.threads.members].
     */
    logical_t (RexxEntry *IsOfType)(RexxThreadContext *, RexxObjectPtr, CSTRING);
    /**
     * Answers whether the object has a method for the name, in any case, as the built-in
     * `hasMethod` method decides (an override does not run). See r[native.threads.members].
     */
    logical_t (RexxEntry *HasMethod)(RexxThreadContext *, RexxObjectPtr, CSTRING);
    /**
     * Loads the package that the name resolves to by the program search, runs its prologue
     * and answers it, or `NULLOBJECT` where loading raised a condition. A package already
     * loaded under the name is answered again without loading it anew.
     */
    RexxPackageObject (RexxEntry *LoadPackage)(RexxThreadContext *, CSTRING);
    /**
     * Loads a package from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition. A package
     * already loaded under the name is answered as it is.
     */
    RexxPackageObject (RexxEntry *LoadPackageFromData)(RexxThreadContext *, CSTRING, CSTRING, size_t);
    /**
     * Loads the native library of the given name, as a package's `loadLibrary` method does,
     * and answers `true` where it is loaded, or `false` where it is not found or its version
     * check or loader raised a condition. A library already loaded is not loaded again. Where
     * the loader leaves by a `Throw` member, this call does not return either, and the calling
     * extension is left too.
     */
    logical_t (RexxEntry *LoadLibrary)(RexxThreadContext *, CSTRING);
    /**
     * Registers the package entry as the native library of the given name, running its loader,
     * and answers `true`. Answers `false` where a library of that name is held already, the
     * entry is null, or its version check or loader raised a condition. Where the loader
     * leaves by a `Throw` member, this call does not return either, and the calling extension
     * is left too.
     */
    logical_t (RexxEntry *RegisterLibrary)(RexxThreadContext *, CSTRING, RexxPackageEntry *);
    /**
     * Answers the class that the name, in any case, names in the context of the running
     * native call, or `NULLOBJECT` where it names no class.
     */
    RexxClassObject (RexxEntry *FindClass)(RexxThreadContext *, CSTRING);
    /**
     * Answers the class that the name, in any case, names in the package, as the built-in
     * `findClass` method of a package finds it, or `NULLOBJECT` where it finds no class. An
     * object that is not a `Package` answers `NULLOBJECT` and holds error 97.1. See
     * r[native.threads.members].
     */
    RexxClassObject (RexxEntry *FindPackageClass)(RexxThreadContext *, RexxPackageObject, CSTRING);
    /**
     * Answers a table of the routines that the package holds, public or not, by name, as the
     * built-in `routines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject (RexxEntry *GetPackageRoutines)(RexxThreadContext *, RexxPackageObject);
    /**
     * Answers a table of the public routines of the package, by name, as the built-in
     * `publicRoutines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject (RexxEntry *GetPackagePublicRoutines)(RexxThreadContext *, RexxPackageObject);
    /**
     * Answers a table of the classes that the package holds, public or not, by name, as the
     * built-in `classes` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject (RexxEntry *GetPackageClasses)(RexxThreadContext *, RexxPackageObject);
    /**
     * Answers a table of the public classes of the package, by name, as the built-in
     * `publicClasses` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject (RexxEntry *GetPackagePublicClasses)(RexxThreadContext *, RexxPackageObject);
    /**
     * Answers a table of the methods that the package defines outside any class, by name, as
     * the built-in `definedMethods` method of a package answers it (an override does not run).
     * See r[native.threads.members].
     */
    RexxDirectoryObject (RexxEntry *GetPackageMethods)(RexxThreadContext *, RexxPackageObject);
    /**
     * Runs the routine with the items of the array as its arguments, or with none for a null
     * array, and answers its result, or `NULLOBJECT` where there is none or a condition was
     * raised or thrown. See r[native.calls.send.thrown].
     */
    RexxObjectPtr (RexxEntry *CallRoutine)(RexxThreadContext *, RexxRoutineObject, RexxArrayObject);
    /**
     * Runs the program file that the name resolves to, with the items of the array as its
     * arguments, or with none for a null array, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised, such as error 3.901 where no program is found.
     * An argument array that is not an `Array` runs nothing.
     */
    RexxObjectPtr (RexxEntry *CallProgram)(RexxThreadContext *, CSTRING, RexxArrayObject);
    /**
     * Makes a `Method` from the source text of the given length under the given name and
     * answers it, or `NULLOBJECT` where compiling it raised a condition.
     */
    RexxMethodObject (RexxEntry *NewMethod)(RexxThreadContext *, CSTRING, CSTRING, size_t);
    /**
     * Makes a `Routine` from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition.
     */
    RexxRoutineObject (RexxEntry *NewRoutine)(RexxThreadContext *, CSTRING, CSTRING, size_t);
    /**
     * Answers whether the object is a `Routine`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t (RexxEntry *IsRoutine)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers whether the object is a `Method`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t (RexxEntry *IsMethod)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers the package of the routine, as the routine's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject (RexxEntry *GetRoutinePackage)(RexxThreadContext *, RexxRoutineObject);
    /**
     * Answers the package of the method, as the method's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject (RexxEntry *GetMethodPackage)(RexxThreadContext *, RexxMethodObject);
    /**
     * Answers the address that a `Pointer` or a `Buffer` in the object's `CSELF` variable
     * holds, or `NULL` where the object has no `CSELF` variable or it holds neither.
     */
    POINTER (RexxEntry *ObjectToCSelf)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *WholeNumberToObject)(RexxThreadContext *, wholenumber_t);
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *UintptrToObject)(RexxThreadContext *, uintptr_t);
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *IntptrToObject)(RexxThreadContext *, intptr_t);
    /**
     * Converts the descriptor's value, read as its type, to an object as a routine's result
     * of that type is converted. Answers `NULLOBJECT` where the descriptor is null, its type
     * is special, optional or unknown, or it holds a null object or `CSTRING`.
     */
    RexxObjectPtr (RexxEntry *ValueToObject)(RexxThreadContext *, ValueDescriptor *);
    /**
     * Answers an Array of the given number of items, each the object `ValueToObject` makes of
     * the descriptor at that position, with an empty slot where it makes none. A null
     * descriptor pointer with a count other than 0 answers `NULLOBJECT`.
     */
    RexxArrayObject (RexxEntry *ValuesToObject)(RexxThreadContext *, ValueDescriptor *, size_t);
    /**
     * Converts the object as an argument of the descriptor's type is converted and stores it
     * in the descriptor's value, leaving type and flags. Answers 0 (false), clearing any
     * condition, where it does not convert or the type is special, optional or unknown.
     */
    logical_t (RexxEntry *ObjectToValue)(RexxThreadContext *, RexxObjectPtr, ValueDescriptor *);
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *StringSizeToObject)(RexxThreadContext *, stringsize_t);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToWholeNumber)(RexxThreadContext *, RexxObjectPtr, wholenumber_t *);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToStringSize)(RexxThreadContext *, RexxObjectPtr, stringsize_t *);
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *Int64ToObject)(RexxThreadContext *, int64_t);
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *UnsignedInt64ToObject)(RexxThreadContext *, uint64_t);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToInt64)(RexxThreadContext *, RexxObjectPtr, int64_t *);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToUnsignedInt64)(RexxThreadContext *, RexxObjectPtr, uint64_t *);
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *Int32ToObject)(RexxThreadContext *, int32_t);
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr (RexxEntry *UnsignedInt32ToObject)(RexxThreadContext *, uint32_t);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToInt32)(RexxThreadContext *, RexxObjectPtr, int32_t *);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToUnsignedInt32)(RexxThreadContext *, RexxObjectPtr, uint32_t *);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToUintptr)(RexxThreadContext *, RexxObjectPtr, uintptr_t *);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToIntptr)(RexxThreadContext *, RexxObjectPtr, intptr_t *);
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToLogical)(RexxThreadContext *, RexxObjectPtr, logical_t *);
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr (RexxEntry *LogicalToObject)(RexxThreadContext *, logical_t);
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr (RexxEntry *DoubleToObject)(RexxThreadContext *, double);
    /**
     * Makes a Rexx number of the `double` rounded to the given number of significant digits
     * and answers it; a value that is not a number becomes `nan`, `+infinity` or
     * `-infinity`.
     */
    RexxObjectPtr (RexxEntry *DoubleToObjectWithPrecision)(RexxThreadContext *, double, size_t);
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t (RexxEntry *ObjectToDouble)(RexxThreadContext *, RexxObjectPtr, double *);
    /**
     * Answers the object's string value as a String, the object itself where it is one, or
     * `NULLOBJECT` where getting the string value raises a condition.
     */
    RexxStringObject (RexxEntry *ObjectToString)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING (RexxEntry *ObjectToStringValue)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Copies the string's bytes from the one-based offset into the buffer, at most the
     * buffer's length, and answers how many it copied: 0 where the offset is 0 or past the
     * end, the buffer is null or the object is not a string.
     */
    size_t (RexxEntry *StringGet)(RexxThreadContext *, RexxStringObject, size_t, POINTER, size_t);
    /**
     * Answers the number of bytes in the string, or 0 where the object is not a string.
     */
    size_t (RexxEntry *StringLength)(RexxThreadContext *, RexxStringObject);
    /**
     * Answers the address of the string's bytes followed by a NUL, the same address each time
     * for the same string, or `NULL` where the object is not a string. The address stays valid
     * until the call ends, or on an attached thread until it detaches or releases the object's
     * local reference.
     */
    CSTRING (RexxEntry *StringData)(RexxThreadContext *, RexxStringObject);
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject (RexxEntry *NewString)(RexxThreadContext *, CSTRING, size_t);
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject (RexxEntry *NewStringFromAsciiz)(RexxThreadContext *, CSTRING);
    /**
     * Answers the string with its ASCII letters in uppercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject (RexxEntry *StringUpper)(RexxThreadContext *, RexxStringObject);
    /**
     * Answers the string with its ASCII letters in lowercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject (RexxEntry *StringLower)(RexxThreadContext *, RexxStringObject);
    /**
     * Answers 1 (true) where the object is an instance of String itself, and 0 (false) for
     * any other object, an instance of a subclass of String included. See
     * r[native.calls.isstring].
     */
    logical_t (RexxEntry *IsString)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Makes a String of the given length, its bytes zeros, whose value the extension writes
     * through `BufferStringData` and then sets with `FinishBufferString`.
     */
    RexxBufferStringObject (RexxEntry *NewBufferString)(RexxThreadContext *, size_t);
    /**
     * Answers the length the buffer string was made with, or the length a `FinishBufferString`
     * gave it once one has; the byte length of any other string; or 0 where the object is not
     * a string.
     */
    size_t (RexxEntry *BufferStringLength)(RexxThreadContext *, RexxBufferStringObject);
    /**
     * Answers the address through which the extension writes the buffer string's bytes, or
     * `NULL` where the object is not a string that `NewBufferString` made. The address stays
     * valid until the call ends, or on an attached thread until it detaches or releases the
     * object's local reference.
     */
    POINTER (RexxEntry *BufferStringData)(RexxThreadContext *, RexxBufferStringObject);
    /**
     * Makes the first given number of bytes written through `BufferStringData`, at most the
     * string's length, its value, and answers the same string. A later call can only shorten
     * it. A string that `NewBufferString` did not make is answered unchanged.
     */
    RexxStringObject (RexxEntry *FinishBufferString)(RexxThreadContext *, RexxBufferStringObject, size_t);
    /**
     * Stores the object in the directory under the name, replacing any entry it had there. A
     * null name is the null string. See r[native.threads.members].
     */
    void (RexxEntry *DirectoryPut)(RexxThreadContext *, RexxDirectoryObject, RexxObjectPtr, CSTRING);
    /**
     * Answers the object the directory holds under the name, or `NULLOBJECT` where it has no
     * entry there. A null name is the null string. See r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *DirectoryAt)(RexxThreadContext *, RexxDirectoryObject, CSTRING);
    /**
     * Removes the entry under the name from the directory and answers the object it held, or
     * `NULLOBJECT` where it had none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *DirectoryRemove)(RexxThreadContext *, RexxDirectoryObject, CSTRING);
    /**
     * Makes a new, empty `Directory`.
     */
    RexxDirectoryObject (RexxEntry *NewDirectory)(RexxThreadContext *);
    /**
     * Answers 1 (true) where the object is an instance of `Directory` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t (RexxEntry *IsDirectory)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers the item at the index of the array, counting from 1, or `NULLOBJECT` where it
     * holds none there. An index of 0 answers `NULLOBJECT` and holds error 93.907, which the
     * caller gets when the call returns. See r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *ArrayAt)(RexxThreadContext *, RexxArrayObject, size_t);
    /**
     * Stores the object in the array at the index, counting from 1. An index of 0 stores
     * nothing and holds error 93.907, which the caller gets when the call returns. See
     * r[native.threads.members].
     */
    void (RexxEntry *ArrayPut)(RexxThreadContext *, RexxArrayObject, RexxObjectPtr, size_t);
    /**
     * Puts the object at the index after the highest one that holds an item and answers that
     * index, or 0 where the append fails. See r[native.threads.members].
     */
    size_t (RexxEntry *ArrayAppend)(RexxThreadContext *, RexxArrayObject, RexxObjectPtr);
    /**
     * Appends a string made of the given number of bytes at the address, as `ArrayAppend`
     * does, and answers its index. A `NULL` address with a nonzero length appends nothing
     * and answers 0. See r[native.threads.members].
     */
    size_t (RexxEntry *ArrayAppendString)(RexxThreadContext *, RexxArrayObject, CSTRING, size_t);
    /**
     * Answers the number of places the array has, empty ones included. For an object that is
     * not an array it answers 0 and holds error 97.1.
     */
    size_t (RexxEntry *ArraySize)(RexxThreadContext *, RexxArrayObject);
    /**
     * Answers the number of items the array holds, empty places not counted. For an object
     * that is not an array it answers 0 and holds error 97.1.
     */
    size_t (RexxEntry *ArrayItems)(RexxThreadContext *, RexxArrayObject);
    /**
     * Answers the number of dimensions of the array, and 1 for an array that has none yet. For
     * an object that is not an array it answers 0 and holds error 97.1.
     */
    size_t (RexxEntry *ArrayDimension)(RexxThreadContext *, RexxArrayObject);
    /**
     * Makes an array of one dimension with the given size and no items. A size above
     * 100000000000000000 holds error 93.959, and one that cannot be allocated holds error 5,
     * each raised in the caller when the call returns; the call then answers `NULLOBJECT`.
     */
    RexxArrayObject (RexxEntry *NewArray)(RexxThreadContext *, size_t);
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject (RexxEntry *ArrayOfOne)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject (RexxEntry *ArrayOfTwo)(RexxThreadContext *, RexxObjectPtr, RexxObjectPtr);
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject (RexxEntry *ArrayOfThree)(RexxThreadContext *, RexxObjectPtr, RexxObjectPtr, RexxObjectPtr);
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject (RexxEntry *ArrayOfFour)(RexxThreadContext *, RexxObjectPtr, RexxObjectPtr, RexxObjectPtr, RexxObjectPtr);
    /**
     * Answers 1 (true) where the object is an instance of `Array` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t (RexxEntry *IsArray)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers the address of the buffer's bytes, which the extension may read and write
     * while the buffer lives, or `NULL` where the object is not a buffer.
     */
    POINTER (RexxEntry *BufferData)(RexxThreadContext *, RexxBufferObject);
    /**
     * Answers the number of bytes the buffer holds, or 0 where the object is not a buffer.
     */
    size_t (RexxEntry *BufferLength)(RexxThreadContext *, RexxBufferObject);
    /**
     * Makes a `Buffer` that holds the given number of bytes, all of them zero. Where it cannot
     * allocate them, the process aborts.
     */
    RexxBufferObject (RexxEntry *NewBuffer)(RexxThreadContext *, size_t);
    /**
     * Answers 1 (true) where the object is an instance of `Buffer` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t (RexxEntry *IsBuffer)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers the address the `Pointer` object holds, or `NULL` for any other object.
     */
    POINTER (RexxEntry *PointerValue)(RexxThreadContext *, RexxPointerObject);
    /**
     * Makes a `Pointer` object that holds the address.
     */
    RexxPointerObject (RexxEntry *NewPointer)(RexxThreadContext *, POINTER);
    /**
     * Answers 1 (true) where the object is an instance of `Pointer` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t (RexxEntry *IsPointer)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers the item of the supplier's current entry, or `.nil` where that place is empty.
     * Past the last entry it answers `NULLOBJECT` and holds error 93.937, which the caller
     * gets when the call returns.
     */
    RexxObjectPtr (RexxEntry *SupplierItem)(RexxThreadContext *, RexxSupplierObject);
    /**
     * Answers the index of the supplier's current entry, or `.nil` where that place in the
     * indexes is empty, as it is where the supplier has more items than indexes. Past the last
     * entry it answers `NULLOBJECT` and holds error 93.937, which the caller gets when the
     * call returns.
     */
    RexxObjectPtr (RexxEntry *SupplierIndex)(RexxThreadContext *, RexxSupplierObject);
    /**
     * Answers 1 (true) where the supplier is at an entry, and 0 (false) where it has moved
     * past its last one.
     */
    logical_t (RexxEntry *SupplierAvailable)(RexxThreadContext *, RexxSupplierObject);
    /**
     * Moves the supplier to its next entry. Past the last entry it holds error 93.937, which
     * the caller gets when the call returns.
     */
    void (RexxEntry *SupplierNext)(RexxThreadContext *, RexxSupplierObject);
    /**
     * Makes a supplier whose entries are the places of the first array, each with the item
     * of the second array at the same place as its index.
     */
    RexxSupplierObject (RexxEntry *NewSupplier)(RexxThreadContext *, RexxArrayObject, RexxArrayObject);
    /**
     * Makes a new, empty stem with the name given, or with the null string as its name where
     * the name is `NULL`.
     */
    RexxStemObject (RexxEntry *NewStem)(RexxThreadContext *, CSTRING);
    /**
     * Stores the object in the stem under the tail, which is used as written and not
     * upper-cased. A null tail is the null string. See r[native.threads.members].
     */
    void (RexxEntry *SetStemElement)(RexxThreadContext *, RexxStemObject, CSTRING, RexxObjectPtr);
    /**
     * Answers the object the stem holds under the tail, used as written, or `NULLOBJECT` where
     * it holds none there, even where the stem has a default. A null tail is the null string.
     * See r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *GetStemElement)(RexxThreadContext *, RexxStemObject, CSTRING);
    /**
     * Removes the object the stem holds under the tail, used as written. A null tail is the
     * null string. See r[native.threads.members].
     */
    void (RexxEntry *DropStemElement)(RexxThreadContext *, RexxStemObject, CSTRING);
    /**
     * Stores the object in the stem under the tail that the index spells as a decimal whole
     * number. See r[native.threads.members].
     */
    void (RexxEntry *SetStemArrayElement)(RexxThreadContext *, RexxStemObject, size_t, RexxObjectPtr);
    /**
     * Answers the object the stem holds under the tail that the index spells as a decimal
     * whole number, or `NULLOBJECT` where it holds none there.
     * See r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *GetStemArrayElement)(RexxThreadContext *, RexxStemObject, size_t);
    /**
     * Removes the object the stem holds under the tail that the index spells as a decimal
     * whole number. See r[native.threads.members].
     */
    void (RexxEntry *DropStemArrayElement)(RexxThreadContext *, RexxStemObject, size_t);
    /**
     * Answers a new `Directory` with an entry for each tail of the stem that holds an
     * object, the tail as its index. The default is not in it.
     * See r[native.threads.members].
     */
    RexxDirectoryObject (RexxEntry *GetAllStemElements)(RexxThreadContext *, RexxStemObject);
    /**
     * Answers the stem's default value, or the stem's name where it has no default.
     * See r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *GetStemValue)(RexxThreadContext *, RexxStemObject);
    /**
     * Answers 1 (true) where the object is an instance of `Stem` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t (RexxEntry *IsStem)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, in the caller once the call returns, replacing any condition the call
     * holds. The call's result is not delivered. A number that names no error raises 98.941
     * instead. See r[native.calls.raise].
     */
    void (RexxEntry *RaiseException0)(RexxThreadContext *, size_t);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void (RexxEntry *RaiseException1)(RexxThreadContext *, size_t, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void (RexxEntry *RaiseException2)(RexxThreadContext *, size_t, RexxObjectPtr, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the items of the
     * array as its substitutions, in the caller once the call returns, replacing any condition
     * the call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void (RexxEntry *RaiseException)(RexxThreadContext *, size_t, RexxArrayObject);
    /**
     * Raises the condition the name gives, in any case, with the description, additional
     * object and result, at the calling clause once the call has delivered its result. A
     * `SYNTAX` name raises error 93.984 instead (r[native.calls.condition.syntax]), and a
     * description, additional object or result handle the call does not hold raises 93.911.
     * See r[native.calls.condition].
     */
    void (RexxEntry *RaiseCondition)(RexxThreadContext *, CSTRING, RexxStringObject, RexxObjectPtr, RexxObjectPtr);
    /**
     * Answers 1 (true) where the call holds a condition, such as one a message it sent
     * raised, and 0 (false) otherwise. See r[native.calls.send].
     */
    logical_t (RexxEntry *CheckCondition)(RexxThreadContext *);
    /**
     * Answers the condition object, a `Directory`, of the condition the call holds, or
     * `NULLOBJECT` where it holds none. See r[native.calls.send].
     */
    RexxDirectoryObject (RexxEntry *GetConditionInfo)(RexxThreadContext *);
    /**
     * Fills the `RexxCondition` record from the condition object's entries, giving the
     * description only where `IsString` counts it a string and the additional object only
     * where it is exactly an `Array`. Its `code` is the error's major number times 1000 plus
     * its minor number, and for `SYNTAX` its `rc` is the major number. See
     * r[native.calls.deviation.173].
     */
    void (RexxEntry *DecodeConditionInfo)(RexxThreadContext *, RexxDirectoryObject, RexxCondition *);
    /**
     * Discards the condition the call holds, so that it is not raised in the caller when the
     * call returns. See r[native.calls.send.cleared].
     */
    void (RexxEntry *ClearCondition)(RexxThreadContext *);
    /**
     * The `.nil` object.
     */
    RexxObjectPtr RexxNil;
    /**
     * The `.true` object, the string `1`.
     */
    RexxObjectPtr RexxTrue;
    /**
     * The `.false` object, the string `0`.
     */
    RexxObjectPtr RexxFalse;
    /**
     * The null string, the string of length 0.
     */
    RexxStringObject RexxNullString;
    /**
     * Answers the address the object's `CSELF` variable holds, a `Pointer`'s value or a
     * `Buffer`'s data, looking in the variables of the scope class and then of the scopes
     * after it in the object's class order, mixins included, and stopping at the first that
     * has a `CSELF` variable. Answers `NULL` where none has one, or the one found holds
     * neither.
     */
    POINTER (RexxEntry *ObjectToCSelfScoped)(RexxThreadContext *, RexxObjectPtr, RexxObjectPtr);
    /**
     * Writes the error report of the `SYNTAX` condition the call holds to the trace output
     * and answers the error's major number. Answers 0 where the call holds no condition or
     * one other than `SYNTAX`.
     */
    wholenumber_t (RexxEntry *DisplayCondition)(RexxThreadContext *);
    /**
     * Answers the address of the `MutableBuffer`'s bytes, writable up to its capacity, or
     * `NULL` where the object is no `MutableBuffer`.
     */
    POINTER (RexxEntry *MutableBufferData)(RexxThreadContext *, RexxMutableBufferObject);
    /**
     * Answers the length of the `MutableBuffer`'s data, or 0 where the object is no
     * `MutableBuffer`.
     */
    size_t (RexxEntry *MutableBufferLength)(RexxThreadContext *, RexxMutableBufferObject);
    /**
     * Sets the length of the `MutableBuffer`'s data, capped at its capacity, and answers the
     * length set, or 0 where the object is no `MutableBuffer`. Where the length grows, the new
     * bytes are set to NUL, including any that were written through `MutableBufferData` first.
     */
    size_t (RexxEntry *SetMutableBufferLength)(RexxThreadContext *, RexxMutableBufferObject, size_t);
    /**
     * Makes an empty `MutableBuffer` whose capacity is the size given and answers it. Where
     * that room cannot be reserved it answers a buffer of capacity 0, with no condition, so
     * check `MutableBufferCapacity` before writing.
     */
    RexxMutableBufferObject (RexxEntry *NewMutableBuffer)(RexxThreadContext *, size_t);
    /**
     * Answers 1 (true) where the object is an instance of `MutableBuffer` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t (RexxEntry *IsMutableBuffer)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Answers the capacity of the `MutableBuffer`, the bytes it can hold without growing, or
     * 0 where the object is no `MutableBuffer`.
     */
    size_t (RexxEntry *MutableBufferCapacity)(RexxThreadContext *, RexxMutableBufferObject);
    /**
     * Grows the `MutableBuffer`'s capacity to hold at least the size given, leaving it as it
     * is where it is already that large, and answers the address of its bytes afterwards, or
     * `NULL` where the object is no `MutableBuffer`. Where the room cannot be reserved the
     * capacity stays as it was and the address is still answered, so check
     * `MutableBufferCapacity` before writing.
     */
    POINTER (RexxEntry *SetMutableBufferCapacity)(RexxThreadContext *, RexxMutableBufferObject, size_t);
    /**
     * Answers the name of the variable the `VariableReference` stands for.
     */
    RexxStringObject (RexxEntry *VariableReferenceName)(RexxThreadContext *, RexxVariableReferenceObject);
    /**
     * Answers the value of the variable the `VariableReference` stands for.
     */
    RexxObjectPtr (RexxEntry *VariableReferenceValue)(RexxThreadContext *, RexxVariableReferenceObject);
    /**
     * Assigns the object to the variable the `VariableReference` stands for.
     */
    void (RexxEntry *SetVariableReferenceValue)(RexxThreadContext *, RexxVariableReferenceObject, RexxObjectPtr);
    /**
     * Answers 1 (true) where the object is an instance of `VariableReference` itself, not of
     * a subclass, and 0 (false) otherwise.
     */
    logical_t (RexxEntry *IsVariableReference)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Stores the object in the `StringTable` under the index the string gives, replacing any
     * item there. A null name is the null string. See r[native.threads.members].
     */
    void (RexxEntry *StringTablePut)(RexxThreadContext *, RexxStringTableObject, RexxObjectPtr, CSTRING);
    /**
     * Answers the item the `StringTable` holds under the index the string gives, or
     * `NULLOBJECT` where it holds none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *StringTableAt)(RexxThreadContext *, RexxStringTableObject, CSTRING);
    /**
     * Removes the entry under the index the string gives from the `StringTable` and answers
     * its item, or `NULLOBJECT` where there is none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr (RexxEntry *StringTableRemove)(RexxThreadContext *, RexxStringTableObject, CSTRING);
    /**
     * Makes an empty `StringTable` and answers it.
     */
    RexxStringTableObject (RexxEntry *NewStringTable)(RexxThreadContext *);
    /**
     * Answers 1 (true) where the object is an instance of `StringTable` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t (RexxEntry *IsStringTable)(RexxThreadContext *, RexxObjectPtr);
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, starting the method search at the scope
     * class as `~name:scope` does, and answers its result, or `NULLOBJECT` where there is none
     * or a condition was raised or thrown. A null name, or an argument array that is null or
     * not an `Array`, sends nothing and answers `NULLOBJECT`. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr (RexxEntry *SendMessageScoped)(RexxThreadContext *, RexxObjectPtr, CSTRING, RexxClassObject, RexxArrayObject);
    /**
     * Answers the interpreter instance the thread context belongs to, the same for every
     * activity of that interpreter. See r[native.threads.instance].
     */
    RexxInstance * (RexxEntry *GetInterpreterInstance)(RexxThreadContext *);
    /**
     * Raises the condition the condition object, a `Directory`, describes, at the calling
     * clause once the call returns, keeping the object's other entries in the condition object
     * it gets. A null handle or one the call does not hold raises 93.911, an object that is
     * not exactly a `Directory` raises 93.948, and one that describes no condition raises
     * 93.983. See r[native.calls.condition-object] and
     * r[native.calls.condition-object.checks].
     */
    void (RexxEntry *RaiseConditionObject)(RexxThreadContext *, RexxDirectoryObject);
    /**
     * Throws the condition the condition object, a `Directory`, describes, as `Throw` does,
     * but returns: the routine goes on and the condition is thrown when it returns. An object
     * that fails the checks of `RaiseConditionObject` raises that error, not thrown. Available
     * from `THREAD_INTERFACE_VERSION_5_3_0`. See r[native.calls.throw-object].
     */
    void (RexxEntry *ThrowObject)(RexxThreadContext *, RexxDirectoryObject);
} RexxThreadInterface;

/**
 * The functions of a native method's context, which a `RexxMethodContext` reaches
 * through its `functions` field and its C++ methods. See r[native.calls.method].
 */
typedef struct {
    /**
     * Holds the version of this table that the interpreter provides,
     * `METHOD_INTERFACE_VERSION`.
     */
    wholenumber_t interfaceVersion;
    /**
     * Answers the method's arguments as an `Array`, an omitted argument an empty slot. Every
     * call answers the same array.
     */
    RexxArrayObject (RexxEntry *GetArguments)(RexxMethodContext *);
    /**
     * Answers the method's argument at the index, counting from 1, or `NULLOBJECT` where
     * that argument was omitted or the index is 0 or past the last argument.
     */
    RexxObjectPtr (RexxEntry *GetArgument)(RexxMethodContext *, size_t);
    /**
     * Answers the name of the message that ran the method, as a `CSTRING` that stays valid
     * at least until the method returns. See r[native.calls.method].
     */
    CSTRING (RexxEntry *GetMessageName)(RexxMethodContext *);
    /**
     * Answers the `Method` object that is running.
     */
    RexxMethodObject (RexxEntry *GetMethod)(RexxMethodContext *);
    /**
     * Answers the method's receiver, the object the message was sent to. See
     * r[native.calls.method].
     */
    RexxObjectPtr (RexxEntry *GetSelf)(RexxMethodContext *);
    /**
     * Answers the class the method sees as its superclass: the scope that follows the
     * method's own in the receiver's method search, or `.nil` where none follows.
     */
    RexxClassObject (RexxEntry *GetSuper)(RexxMethodContext *);
    /**
     * Answers the method's scope, the class whose definition holds the method. See
     * r[native.calls.method].
     */
    RexxObjectPtr (RexxEntry *GetScope)(RexxMethodContext *);
    /**
     * Assigns the value to the object variable the name gives, in any case, in the method's
     * scope. A `NULLOBJECT` value, or a handle the call does not hold, drops the variable. On
     * a stem name, a value that is not a stem makes a new stem with that value as its default,
     * and `NULLOBJECT` leaves an empty stem. A compound name, or one that starts with a digit
     * or a period, is ignored. See r[native.calls.method].
     */
    void (RexxEntry *SetObjectVariable)(RexxMethodContext *, CSTRING, RexxObjectPtr);
    /**
     * Answers the value of the object variable the name gives, in any case, in the method's
     * scope, or `NULLOBJECT` where it has none. A stem name always answers a stem, made and
     * assigned on the first read. A compound name, or one that starts with a digit or a
     * period, is ignored and answers `NULLOBJECT`. See r[native.calls.method].
     */
    RexxObjectPtr (RexxEntry *GetObjectVariable)(RexxMethodContext *, CSTRING);
    /**
     * Drops the object variable the name gives, in any case, in the method's scope. A stem
     * variable is left holding a new empty stem. A compound name, or one that starts with a
     * digit or a period, is ignored.
     */
    void (RexxEntry *DropObjectVariable)(RexxMethodContext *, CSTRING);
    /**
     * Sends a message and answers its result, or `NULLOBJECT` where there is none. A null
     * object, name or argument array stands for the method's own receiver, message name or
     * arguments, and a class as the scope selects the method as `~name:class` does.
     */
    RexxObjectPtr (RexxEntry *ForwardMessage)(RexxMethodContext *, RexxObjectPtr, CSTRING, RexxClassObject, RexxArrayObject);
    /**
     * Reserves the receiver's guard lock for the method's scope, as `GUARD ON` does, waiting
     * while another thread holds it. Does nothing where the method holds it already.
     */
    void (RexxEntry *SetGuardOn)(RexxMethodContext *);
    /**
     * Releases the receiver's guard lock for the method's scope, as `GUARD OFF` does. Does
     * nothing where the method does not hold it.
     */
    void (RexxEntry *SetGuardOff)(RexxMethodContext *);
    /**
     * Answers the class the name, in any case, names in the package that defines the
     * method's scope, or `NULLOBJECT` where it names no class.
     */
    RexxClassObject (RexxEntry *FindContextClass)(RexxMethodContext *, CSTRING);
    /**
     * Answers the C pointer the receiver keeps in its `CSELF` object variable, looked up
     * from the method's scope upward: a `Pointer`'s value or a `Buffer`'s data. Answers
     * `NULL` where there is none.
     */
    POINTER (RexxEntry *GetCSelf)(RexxMethodContext *);
    /**
     * Allocates a block of the given number of bytes that the receiver keeps until it is
     * freed, and answers its address.
     */
    POINTER (RexxEntry *AllocateObjectMemory)(RexxMethodContext *, size_t);
    /**
     * Frees a block that `AllocateObjectMemory` or `ReallocateObjectMemory` answered for the
     * receiver. An address the receiver did not allocate is ignored.
     */
    void (RexxEntry *FreeObjectMemory)(RexxMethodContext *, POINTER);
    /**
     * Resizes a block the receiver allocated: answers the same address where the size is not
     * larger, else a new block holding the old bytes, the old one freed. Answers `NULL` for
     * an address the receiver did not allocate.
     */
    POINTER (RexxEntry *ReallocateObjectMemory)(RexxMethodContext *, POINTER, size_t);
    /**
     * Answers a `VariableReference` to the object variable the name gives, in any case, in the
     * method's scope, or `NULLOBJECT` where the name is no simple or stem variable name.
     */
    RexxVariableReferenceObject (RexxEntry *GetObjectVariableReference)(RexxMethodContext *, CSTRING);
    /**
     * Waits until the object variable the name gives is assigned, then holds the receiver's
     * guard lock and answers the variable's value, or `NULLOBJECT` where it has none. A name
     * that is no simple or stem name answers `NULLOBJECT` at once.
     */
    RexxObjectPtr (RexxEntry *SetGuardOnWhenUpdated)(RexxMethodContext *, CSTRING);
    /**
     * Releases the receiver's guard lock, waits until the object variable the name gives is
     * assigned, and answers its value, or `NULLOBJECT` where it has none. A name that is no
     * simple or stem name answers `NULLOBJECT` at once.
     */
    RexxObjectPtr (RexxEntry *SetGuardOffWhenUpdated)(RexxMethodContext *, CSTRING);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, as `RaiseException0` does, but the call does not return: the method's
     * code after it does not run. Only the thread that runs the call may call it: from another
     * thread it does nothing and returns, and the call raises 98.983 once it returns. See
     * r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException0)(RexxMethodContext *, size_t);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, as `RaiseException1` does, but the call does not return: the
     * method's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException1)(RexxMethodContext *, size_t, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, as `RaiseException2` does, but the call does not return: the
     * method's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException2)(RexxMethodContext *, size_t, RexxObjectPtr, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
     * items as its substitutions, as `RaiseException` does, but the call does not return: the
     * method's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException)(RexxMethodContext *, size_t, RexxArrayObject);
    /**
     * Raises the condition the name gives, with the description, additional object and result
     * where given, as `RaiseCondition` does, but the call does not return. The result, where
     * given, is what the method answers; where none is given it answers nothing. A `SYNTAX`
     * name raises error 93.984 instead. See r[native.calls.condition.syntax]. Only the thread
     * that runs the call may call it: from another thread it does nothing and returns, and the
     * call raises 98.983 once it returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowCondition)(RexxMethodContext *, CSTRING, RexxStringObject, RexxObjectPtr, RexxObjectPtr);
    /**
     * Throws the condition the name gives, with the RC, description and additional object
     * where given, at the clause that sent the message, and does not return. Available from
     * `METHOD_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
     * r[native.calls.throw] and r[native.calls.throw.arguments]. Only the thread that runs the
     * call may call it: from another thread it does nothing and returns, and the call raises
     * 98.983 once it returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *Throw)(RexxMethodContext *, CSTRING, RexxObjectPtr, RexxStringObject, RexxObjectPtr);
} MethodContextInterface;

/**
 * The functions of a native routine's context, which a `RexxCallContext` reaches
 * through its `functions` field and its C++ methods.
 */
typedef struct {
    /**
     * Holds the version of this table that the interpreter provides,
     * `CALL_INTERFACE_VERSION`.
     */
    wholenumber_t interfaceVersion;
    /**
     * Answers the routine's arguments as an `Array`, an omitted argument an empty slot.
     * Every call answers the same array. See r[native.calls.arglist].
     */
    RexxArrayObject (RexxEntry *GetArguments)(RexxCallContext *);
    /**
     * Answers the routine's argument at the index, counting from 1, or `NULLOBJECT` where
     * that argument was omitted or the index is 0 or past the last argument.
     */
    RexxObjectPtr (RexxEntry *GetArgument)(RexxCallContext *, size_t);
    /**
     * Answers the name the routine was called by, as the call wrote it, as a `CSTRING` that
     * stays valid at least until the routine returns. See r[native.calls.name].
     */
    CSTRING (RexxEntry *GetRoutineName)(RexxCallContext *);
    /**
     * Answers the `Routine` object that is running.
     */
    RexxRoutineObject (RexxEntry *GetRoutine)(RexxCallContext *);
    /**
     * Assigns the value to the caller's variable the name gives, in any case, a stem or
     * compound name included. A `NULLOBJECT` value assigns nothing. In a routine that no Rexx
     * code called, such as one `CallRoutine` runs, it does nothing. See
     * r[native.calls.variables].
     */
    void (RexxEntry *SetContextVariable)(RexxCallContext *, CSTRING, RexxObjectPtr);
    /**
     * Answers the value of the caller's variable the name gives, in any case, a compound name
     * included, or `NULLOBJECT` where it has none. A symbol that starts with a digit, a
     * number, one whose `E` lacks digits, such as `.5E`, and a single period answer themselves
     * as a String. An environment symbol such as `.nil`, and a name that is no symbol, answer
     * `NULLOBJECT`. In a routine that no Rexx code called, such as one `CallRoutine` runs, it
     * answers `NULLOBJECT`. See r[native.calls.variables] and
     * r[native.calls.variables.symbols].
     */
    RexxObjectPtr (RexxEntry *GetContextVariable)(RexxCallContext *, CSTRING);
    /**
     * Drops the caller's variable the name gives, in any case, a stem or compound name
     * included. In a routine that no Rexx code called, such as one `CallRoutine` runs, it does
     * nothing. See r[native.calls.variables].
     */
    void (RexxEntry *DropContextVariable)(RexxCallContext *, CSTRING);
    /**
     * Answers a `Directory` of the caller's variables and their values. In a routine that no
     * Rexx code called, such as one `CallRoutine` runs, the Directory is empty.
     */
    RexxDirectoryObject (RexxEntry *GetAllContextVariables)(RexxCallContext *);
    /**
     * Answers the object where it is a `Stem`, and otherwise the caller's stem variable that
     * the object's string value names, in any case, with or without its final period.
     * Answers `NULLOBJECT` where that value is no stem name.
     */
    RexxStemObject (RexxEntry *ResolveStemVariable)(RexxCallContext *, RexxObjectPtr);
    /**
     * Raises `SYNTAX` error 40.1 naming the routine, which the caller gets once the routine
     * returns. The routine goes on running. See r[native.calls.raise].
     */
    void (RexxEntry *InvalidRoutine)(RexxCallContext *);
    /**
     * Answers the caller's `NUMERIC DIGITS` setting. See r[native.calls.numeric].
     */
    stringsize_t (RexxEntry *GetContextDigits)(RexxCallContext *);
    /**
     * Answers the caller's `NUMERIC FUZZ` setting. See r[native.calls.numeric].
     */
    stringsize_t (RexxEntry *GetContextFuzz)(RexxCallContext *);
    /**
     * Answers 1 (true) where the caller's `NUMERIC FORM` is `ENGINEERING` and 0 (false)
     * where it is `SCIENTIFIC`. See r[native.calls.numeric].
     */
    logical_t (RexxEntry *GetContextForm)(RexxCallContext *);
    /**
     * Answers the caller's `RexxContext` object, the one `.context` gives in the calling
     * Rexx code.
     */
    RexxObjectPtr (RexxEntry *GetCallerContext)(RexxCallContext *);
    /**
     * Answers the class that a period followed by the name, in any case, gives in the
     * calling Rexx code, or `NULLOBJECT` where that is no class.
     */
    RexxClassObject (RexxEntry *FindContextClass)(RexxCallContext *, CSTRING);
    /**
     * Answers a `VariableReference` to the caller's variable the name gives, in any case, or
     * `NULLOBJECT` where the name is no simple or stem variable name. In a routine that no
     * Rexx code called, such as one `CallRoutine` runs, it answers `NULLOBJECT`.
     */
    RexxVariableReferenceObject (RexxEntry *GetContextVariableReference)(RexxCallContext *, CSTRING);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, as `RaiseException0` does, but the call does not return: the routine's
     * code after it does not run. Only the thread that runs the call may call it: from another
     * thread it does nothing and returns, and the call raises 98.983 once it returns. See
     * r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException0)(RexxCallContext *, size_t);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, as `RaiseException1` does, but the call does not return: the
     * routine's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException1)(RexxCallContext *, size_t, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, as `RaiseException2` does, but the call does not return: the
     * routine's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException2)(RexxCallContext *, size_t, RexxObjectPtr, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
     * items as its substitutions, as `RaiseException` does, but the call does not return: the
     * routine's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowException)(RexxCallContext *, size_t, RexxArrayObject);
    /**
     * Raises the condition the name gives, with the description, additional object and result
     * where given, as `RaiseCondition` does, but the call does not return. The result, where
     * given, is what the routine answers; where none is given, a function call raises error
     * 44.1. A `SYNTAX` name raises error 93.984 instead. See r[native.calls.condition.syntax].
     * Only the thread that runs the call may call it: from another thread it does nothing and
     * returns, and the call raises 98.983 once it returns. See
     * r[native.threads.context.deviation.19].
     */
    void (RexxEntry *ThrowCondition)(RexxCallContext *, CSTRING, RexxStringObject, RexxObjectPtr, RexxObjectPtr);
    /**
     * Throws the condition the name gives, with the RC, description and additional object
     * where given, at the clause that called the routine, and does not return. Available from
     * `CALL_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
     * r[native.calls.throw] and r[native.calls.throw.arguments]. Only the thread that runs the
     * call may call it: from another thread it does nothing and returns, and the call raises
     * 98.983 once it returns. See r[native.threads.context.deviation.19].
     */
    void (RexxEntry *Throw)(RexxCallContext *, CSTRING, RexxObjectPtr, RexxStringObject, RexxObjectPtr);
} CallContextInterface;

/**
 * The functions of the context a system exit or a command handler receives, which a
 * `RexxExitContext` reaches through its `functions` field and its C++ methods. For a
 * command handler, see r[native.handlers.context].
 */
typedef struct {
    /**
     * Holds the version of this table that the interpreter provides,
     * `EXIT_INTERFACE_VERSION`.
     */
    wholenumber_t interfaceVersion;
    /**
     * Assigns the value to the variable the name gives, in any case, of the Rexx code the
     * handler was called for, a stem or compound name included. A `NULLOBJECT` value assigns
     * nothing. See r[native.handlers.context].
     */
    void (RexxEntry *SetContextVariable)(RexxExitContext *, CSTRING, RexxObjectPtr);
    /**
     * Answers the value of the variable the name gives, in any case, of the Rexx code the
     * handler was called for, a compound name included, or `NULLOBJECT` where it has none. A
     * symbol that starts with a digit, a number, one whose `E` lacks digits, such as `.5E`,
     * and a single period answer themselves as a String. An environment symbol such as `.nil`,
     * and a name that is no symbol, answer `NULLOBJECT`. See r[native.handlers.context] and
     * r[native.calls.variables.symbols].
     */
    RexxObjectPtr (RexxEntry *GetContextVariable)(RexxExitContext *, CSTRING);
    /**
     * Drops the variable the name gives, in any case, of the Rexx code the handler was called
     * for, a stem or compound name included. See r[native.handlers.context].
     */
    void (RexxEntry *DropContextVariable)(RexxExitContext *, CSTRING);
    /**
     * Answers a `Directory` of the variables of the Rexx code the handler was called for and
     * their values.
     */
    RexxDirectoryObject (RexxEntry *GetAllContextVariables)(RexxExitContext *);
    /**
     * Answers the `RexxContext` object of the Rexx code the handler was called for, the one
     * `.context` gives there.
     */
    RexxObjectPtr (RexxEntry *GetCallerContext)(RexxExitContext *);
    /**
     * Answers a `VariableReference` to the variable the name gives, in any case, of the Rexx
     * code the handler was called for, or `NULLOBJECT` where the name is no simple or stem
     * variable name.
     */
    RexxVariableReferenceObject (RexxEntry *GetContextVariableReference)(RexxExitContext *, CSTRING);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, and leaves the handler at once: the call does not return. Only the thread
     * that runs the call may call it.
     */
    void (RexxEntry *ThrowException0)(RexxExitContext *, size_t);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, and leaves the handler at once: the call does not return. Only the
     * thread that runs the call may call it.
     */
    void (RexxEntry *ThrowException1)(RexxExitContext *, size_t, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, and leaves the handler at once: the call does not return. Only the
     * thread that runs the call may call it.
     */
    void (RexxEntry *ThrowException2)(RexxExitContext *, size_t, RexxObjectPtr, RexxObjectPtr);
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
     * items as its substitutions, and leaves the handler at once: the call does not return.
     * Only the thread that runs the call may call it.
     */
    void (RexxEntry *ThrowException)(RexxExitContext *, size_t, RexxArrayObject);
    /**
     * Raises the condition the name gives, with the description, additional object and result
     * where given, and leaves the handler at once: the call does not return. From a command
     * handler, RC is then set as for a handler that answers `NULLOBJECT`. A `SYNTAX` name
     * raises error 93.984 instead. Only the thread that runs the call may call it.
     */
    void (RexxEntry *ThrowCondition)(RexxExitContext *, CSTRING, RexxStringObject, RexxObjectPtr, RexxObjectPtr);
    /**
     * Throws the condition the name gives, with the RC, description and additional object
     * where given, at the clause that issued the command or that the exit was called for, and
     * does not return. From a command handler it leaves RC unset. Available from
     * `EXIT_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
     * r[native.calls.throw.handler] and r[native.calls.throw.exit]. Only the thread that runs
     * the call may call it.
     */
    void (RexxEntry *Throw)(RexxExitContext *, CSTRING, RexxObjectPtr, RexxStringObject, RexxObjectPtr);
} ExitContextInterface;

/**
 * The functions a command handler uses to read and write a command's redirected input
 * and output, which a `RexxIORedirectorContext` reaches through its `functions` field and
 * its C++ methods. Only a handler of type `REDIRECTING_COMMAND_ENVIRONMENT` gets this
 * context. The input is gathered before the handler is called, and the lines it writes
 * reach their targets only when it returns.
 */
typedef struct {
    /**
     * Holds the version of this table that the interpreter provides,
     * `REDIRECT_INTERFACE_VERSION`.
     */
    wholenumber_t interfaceVersion;
    /**
     * Stores the address and length of the command's next input line through the two
     * pointers, or `NULL` and 0 past the last line or where input is not redirected. The
     * line is NUL-terminated and stays valid until the handler returns.
     */
    void (RexxEntry *ReadInput)(RexxIORedirectorContext *, CSTRING *, size_t *);
    /**
     * Stores the address and length of one buffer holding every input line not yet read, each
     * ended by a line feed, or `NULL` and 0 where input is not redirected. Every call answers
     * the same NUL-terminated buffer, valid until the handler returns. It marks every line
     * read, so a later `ReadInput` reads nothing.
     */
    void (RexxEntry *ReadInputBuffer)(RexxIORedirectorContext *, CSTRING *, size_t *);
    /**
     * Writes the bytes at the address, of the given length, as one line of the command's
     * output, whatever they hold. Does nothing where output is not redirected.
     */
    void (RexxEntry *WriteOutput)(RexxIORedirectorContext *, CSTRING, size_t);
    /**
     * Writes the bytes at the address, of the given length, as one line of the command's
     * error stream, among the output lines where both share a target. Does nothing where
     * error is not redirected.
     */
    void (RexxEntry *WriteError)(RexxIORedirectorContext *, CSTRING, size_t);
    /**
     * Writes the bytes to the command's output, ending a line at each line feed or carriage
     * return and line feed, even one split across two calls. A partial last line is continued
     * by the next `WriteOutputBuffer`, or ended as a line of its own by a `WriteOutput` or the
     * handler's return, when a lone carriage return left at its end is dropped. Does nothing
     * where output is not redirected.
     */
    void (RexxEntry *WriteOutputBuffer)(RexxIORedirectorContext *, CSTRING, size_t);
    /**
     * Writes the bytes to the command's error stream, split into lines as `WriteOutputBuffer`
     * splits them, a `WriteError` taking the place of `WriteOutput`, and among the output
     * lines where both share a target. Does nothing where error is not redirected.
     */
    void (RexxEntry *WriteErrorBuffer)(RexxIORedirectorContext *, CSTRING, size_t);
    /**
     * Answers 1 (true) where the command's input is redirected, so the read members read it,
     * else 0 (false).
     */
    logical_t (RexxEntry *IsInputRedirected)(RexxIORedirectorContext *);
    /**
     * Answers 1 (true) where the command's output is redirected, so the output members write
     * to it, else 0 (false).
     */
    logical_t (RexxEntry *IsOutputRedirected)(RexxIORedirectorContext *);
    /**
     * Answers 1 (true) where the command's error stream is redirected, to its own target or
     * to the output's, else 0 (false).
     */
    logical_t (RexxEntry *IsErrorRedirected)(RexxIORedirectorContext *);
    /**
     * Answers 1 (true) where the command's output and error streams are redirected to one
     * target, so error lines go among the output lines in the order written, else 0 (false).
     */
    logical_t (RexxEntry *AreOutputAndErrorSameTarget)(RexxIORedirectorContext *);
    /**
     * Answers 1 (true) where the command was issued under an `ADDRESS ... WITH` redirection,
     * else 0 (false). Without one, the read members read nothing and the writes are dropped.
     */
    logical_t (RexxEntry *IsRedirectionRequested)(RexxIORedirectorContext *);
} IORedirectorInterface;
/* END GENERATED tables */

/* BEGIN GENERATED context-structs */
/**
 * `RexxInstance_`.
 */
struct RexxInstance_ {
    /**
     * The instance's interface table, set by the interpreter. Each C++ method of the
     * context calls the member of the same name. See r[native.header.context-methods].
     */
    RexxInstanceInterface *functions;
    /**
     * The pointer the `APPLICATION_DATA` option gave when the instance was created,
     * else NULL. `GetApplicationData` answers it. See
     * r[native.header.context-methods].
     */
    void *applicationData;
#ifdef __cplusplus
    /**
     * Ends the interpreter instance and returns once it has ended. It does nothing when called
     * from a thread running a native call of that interpreter, or for an interpreter that no
     * embedding program created. A thread still attached afterwards has each later callback
     * refused. See r[native.threads.end.deviation.176].
     */
    void Terminate() { functions->Terminate(this); }
    /**
     * Stores through the pointer a thread context for the calling thread, attached as an
     * activity of its own or, in a native call, that call's, and answers `true`. Answers
     * `false`, storing `NULL`, where the interpreter refuses. See r[native.threads.attach].
     */
    logical_t AttachThread(RexxThreadContext **a1) { return functions->AttachThread(this, a1); }
    /**
     * Answers the version of the interpreter, `REXX_CURRENT_INTERPRETER_VERSION`, in the
     * form `0x00xxyyzz`. See r[native.header.versions].
     */
    size_t InterpreterVersion() { return functions->InterpreterVersion(this); }
    /**
     * Answers the language level the interpreter implements, `REXX_CURRENT_LANGUAGE_LEVEL`,
     * in the form `0x0000mmnn`. See r[native.header.versions].
     */
    size_t LanguageLevel() { return functions->LanguageLevel(this); }
    /**
     * Asks every activity of the interpreter that is running a message to halt, taking the
     * HALT condition at its next clause. An attached thread running no message is not asked,
     * and the next message it sends runs unhalted. It may be called from any thread, and does
     * nothing once the interpreter has ended. See r[native.threads.halt].
     */
    void Halt() { functions->Halt(this); }
    /**
     * Turns the external trace of every activity of the interpreter that runs Rexx code on
     * (`true`) or off (`false`). It may be called from any thread, and does nothing once the
     * interpreter has ended. See r[native.threads.trace].
     */
    void SetTrace(logical_t a1) { functions->SetTrace(this, a1); }
    /**
     * Makes the handler, of type `DIRECT_COMMAND_ENVIRONMENT` or
     * `REDIRECTING_COMMAND_ENVIRONMENT`, run the commands sent to the environment name, in any
     * case, in place of the one it had. Any other type, a null name or a null handler
     * registers nothing. See r[native.handlers.add].
     */
    void AddCommandEnvironment(const char *a1, REXXPFN a2, int a3) { functions->AddCommandEnvironment(this, a1, a2, a3); }
    /**
     * Adds the handler as `AddCommandEnvironment` does, but over the one in use under the
     * name, which `.CommandHandler~deregister` uncovers again. Answers `true` where it was
     * added, and `false` otherwise. See r[native.handlers.add].
     */
    logical_t StackCommandEnvironment(const char *a1, REXXPFN a2, int a3) { return functions->StackCommandEnvironment(this, a1, a2, a3); }
#endif
};

/**
 * `RexxThreadContext_`.
 */
struct RexxThreadContext_ {
    /**
     * The interpreter instance the thread belongs to, set by the interpreter. Every
     * thread context of one interpreter links the same instance. See
     * r[native.threads.instance].
     */
    RexxInstance *instance;
    /**
     * The thread context's interface table, set by the interpreter. Most C++ methods of the
     * context call a member of this table, not always the one of the same name. See
     * r[native.header.context-methods].
     */
    RexxThreadInterface *functions;
#ifdef __cplusplus
    /**
     * Undoes one `AttachThread` of the calling thread. The last one ends the thread's activity
     * and releases the references it made. Through an attached thread's context from another
     * thread it does nothing; through a native call's context from another thread it does
     * nothing, and that call raises 98.983 once it returns. See r[native.threads.attach],
     * r[native.threads.attach.deviation.177] and r[native.threads.context.deviation.19].
     */
    void DetachThread() { functions->DetachThread(this); }
    /**
     * Asks only the activity of this thread context to halt, at its next clause. Called
     * through an attached thread's context from another thread, it does nothing.
     * See r[native.threads.halt].
     */
    void HaltThread() { functions->HaltThread(this); }
    /**
     * Turns the external trace of this thread context's activity on (`true`) or off
     * (`false`), from the clause after the one that made the call.
     * See r[native.threads.trace].
     */
    void SetThreadTrace(logical_t a1) { functions->SetThreadTrace(this, a1); }
    /**
     * Holds the object until `ReleaseGlobalReference` releases it, so that its handle stays
     * valid in later native calls, and answers that handle, or `NULLOBJECT` where the handle
     * names no object. Each request adds a hold: an object requested twice answers the same
     * handle and stays held until it has been released twice.
     */
    RexxObjectPtr RequestGlobalReference(RexxObjectPtr a1) { return functions->RequestGlobalReference(this, a1); }
    /**
     * Releases one hold that `RequestGlobalReference` took; once each request has been
     * released, the object can be collected when nothing else holds it. The handle still
     * names the object until it is collected. A handle that names no global reference is
     * ignored.
     */
    void ReleaseGlobalReference(RexxObjectPtr a1) { functions->ReleaseGlobalReference(this, a1); }
    /**
     * Drops the local reference that keeps the object alive, so that it can be collected once
     * nothing else holds it. The handle still names the object until it is collected. On an
     * attached thread's context it also drops the copies made for the object, so an address
     * that `StringData`, `ObjectToStringValue` or `BufferStringData` answered for it is no
     * longer valid.
     */
    void ReleaseLocalReference(RexxObjectPtr a1) { functions->ReleaseLocalReference(this, a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, and answers its result, or `NULLOBJECT`
     * where there is none or a condition was raised or thrown. A null array, or an object that
     * is not an `Array`, sends nothing and answers `NULLOBJECT` with no condition. See
     * r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage(RexxObjectPtr a1, CSTRING a2, RexxArrayObject a3) { return functions->SendMessage(this, a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with no arguments and
     * answers its result, or `NULLOBJECT` where there is none or a condition was raised or
     * thrown. See r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage0(RexxObjectPtr a1, CSTRING a2) { return functions->SendMessage0(this, a1, a2); }
    /**
     * Sends the message named by the string, in any case, to the object with one argument,
     * omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where there is
     * none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage1(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3) { return functions->SendMessage1(this, a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with two arguments,
     * each omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage2(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3, RexxObjectPtr a4) { return functions->SendMessage2(this, a1, a2, a3, a4); }
    /**
     * Answers the directory that `.local` names.
     */
    RexxDirectoryObject GetLocalEnvironment() { return functions->GetLocalEnvironment(this); }
    /**
     * Answers the directory that `.environment` names.
     */
    RexxDirectoryObject GetGlobalEnvironment() { return functions->GetGlobalEnvironment(this); }
    /**
     * Answers whether the object is an instance of the class, as the built-in `isInstanceOf`
     * method decides (an override does not run), and `false` where the handle names no object.
     * A handle that is not a class answers `false` and holds error 88.914, which the caller
     * gets when the call returns. See r[native.threads.members].
     */
    logical_t IsInstanceOf(RexxObjectPtr a1, RexxClassObject a2) { return functions->IsInstanceOf(this, a1, a2); }
    /**
     * Answers whether the object is an instance of the class that the name names, found as
     * `FindClass` finds it, and `false` where the name names no class.
     * See r[native.threads.members].
     */
    logical_t IsOfType(RexxObjectPtr a1, CSTRING a2) { return functions->IsOfType(this, a1, a2); }
    /**
     * Answers whether the object has a method for the name, in any case, as the built-in
     * `hasMethod` method decides (an override does not run). See r[native.threads.members].
     */
    logical_t HasMethod(RexxObjectPtr a1, CSTRING a2) { return functions->HasMethod(this, a1, a2); }
    /**
     * Loads the package that the name resolves to by the program search, runs its prologue
     * and answers it, or `NULLOBJECT` where loading raised a condition. A package already
     * loaded under the name is answered again without loading it anew.
     */
    RexxPackageObject LoadPackage(CSTRING a1) { return functions->LoadPackage(this, a1); }
    /**
     * Loads a package from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition. A package
     * already loaded under the name is answered as it is.
     */
    RexxPackageObject LoadPackageFromData(CSTRING a1, CSTRING a2, size_t a3) { return functions->LoadPackageFromData(this, a1, a2, a3); }
    /**
     * Loads the native library of the given name, as a package's `loadLibrary` method does,
     * and answers `true` where it is loaded, or `false` where it is not found or its version
     * check or loader raised a condition. A library already loaded is not loaded again. Where
     * the loader leaves by a `Throw` member, this call does not return either, and the calling
     * extension is left too.
     */
    logical_t LoadLibrary(CSTRING a1) { return functions->LoadLibrary(this, a1); }
    /**
     * Registers the package entry as the native library of the given name, running its loader,
     * and answers `true`. Answers `false` where a library of that name is held already, the
     * entry is null, or its version check or loader raised a condition. Where the loader
     * leaves by a `Throw` member, this call does not return either, and the calling extension
     * is left too.
     */
    logical_t RegisterLibrary(CSTRING a1, RexxPackageEntry *a2) { return functions->RegisterLibrary(this, a1, a2); }
    /**
     * Answers the class that the name, in any case, names in the context of the running
     * native call, or `NULLOBJECT` where it names no class.
     */
    RexxClassObject FindClass(CSTRING a1) { return functions->FindClass(this, a1); }
    /**
     * Answers the class that the name, in any case, names in the package, as the built-in
     * `findClass` method of a package finds it, or `NULLOBJECT` where it finds no class. An
     * object that is not a `Package` answers `NULLOBJECT` and holds error 97.1. See
     * r[native.threads.members].
     */
    RexxClassObject FindPackageClass(RexxPackageObject a1, CSTRING a2) { return functions->FindPackageClass(this, a1, a2); }
    /**
     * Answers a table of the routines that the package holds, public or not, by name, as the
     * built-in `routines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageRoutines(RexxPackageObject a1) { return functions->GetPackageRoutines(this, a1); }
    /**
     * Answers a table of the public routines of the package, by name, as the built-in
     * `publicRoutines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicRoutines(RexxPackageObject a1) { return functions->GetPackagePublicRoutines(this, a1); }
    /**
     * Answers a table of the classes that the package holds, public or not, by name, as the
     * built-in `classes` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageClasses(RexxPackageObject a1) { return functions->GetPackageClasses(this, a1); }
    /**
     * Answers a table of the public classes of the package, by name, as the built-in
     * `publicClasses` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicClasses(RexxPackageObject a1) { return functions->GetPackagePublicClasses(this, a1); }
    /**
     * Answers a table of the methods that the package defines outside any class, by name, as
     * the built-in `definedMethods` method of a package answers it (an override does not run).
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetPackageMethods(RexxPackageObject a1) { return functions->GetPackageMethods(this, a1); }
    /**
     * Runs the routine with the items of the array as its arguments, or with none for a null
     * array, and answers its result, or `NULLOBJECT` where there is none or a condition was
     * raised or thrown. See r[native.calls.send.thrown].
     */
    RexxObjectPtr CallRoutine(RexxRoutineObject a1, RexxArrayObject a2) { return functions->CallRoutine(this, a1, a2); }
    /**
     * Runs the program file that the name resolves to, with the items of the array as its
     * arguments, or with none for a null array, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised, such as error 3.901 where no program is found.
     * An argument array that is not an `Array` runs nothing.
     */
    RexxObjectPtr CallProgram(CSTRING a1, RexxArrayObject a2) { return functions->CallProgram(this, a1, a2); }
    /**
     * Makes a `Method` from the source text of the given length under the given name and
     * answers it, or `NULLOBJECT` where compiling it raised a condition.
     */
    RexxMethodObject NewMethod(CSTRING a1, CSTRING a2, size_t a3) { return functions->NewMethod(this, a1, a2, a3); }
    /**
     * Makes a `Routine` from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition.
     */
    RexxRoutineObject NewRoutine(CSTRING a1, CSTRING a2, size_t a3) { return functions->NewRoutine(this, a1, a2, a3); }
    /**
     * Answers whether the object is a `Routine`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsRoutine(RexxObjectPtr a1) { return functions->IsRoutine(this, a1); }
    /**
     * Answers whether the object is a `Method`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsMethod(RexxObjectPtr a1) { return functions->IsMethod(this, a1); }
    /**
     * Answers the package of the routine, as the routine's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetRoutinePackage(RexxRoutineObject a1) { return functions->GetRoutinePackage(this, a1); }
    /**
     * Answers the package of the method, as the method's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetMethodPackage(RexxMethodObject a1) { return functions->GetMethodPackage(this, a1); }
    /**
     * Answers the address that a `Pointer` or a `Buffer` in the object's `CSELF` variable
     * holds, or `NULL` where the object has no `CSELF` variable or it holds neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1) { return functions->ObjectToCSelf(this, a1); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumberToObject(wholenumber_t a1) { return functions->WholeNumberToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr UintptrToObject(uintptr_t a1) { return functions->UintptrToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr IntptrToObject(intptr_t a1) { return functions->IntptrToObject(this, a1); }
    /**
     * Converts the descriptor's value, read as its type, to an object as a routine's result
     * of that type is converted. Answers `NULLOBJECT` where the descriptor is null, its type
     * is special, optional or unknown, or it holds a null object or `CSTRING`.
     */
    RexxObjectPtr ValueToObject(ValueDescriptor *a1) { return functions->ValueToObject(this, a1); }
    /**
     * Answers an Array of the given number of items, each the object `ValueToObject` makes of
     * the descriptor at that position, with an empty slot where it makes none. A null
     * descriptor pointer with a count other than 0 answers `NULLOBJECT`.
     */
    RexxArrayObject ValuesToObject(ValueDescriptor *a1, size_t a2) { return functions->ValuesToObject(this, a1, a2); }
    /**
     * Converts the object as an argument of the descriptor's type is converted and stores it
     * in the descriptor's value, leaving type and flags. Answers 0 (false), clearing any
     * condition, where it does not convert or the type is special, optional or unknown.
     */
    logical_t ObjectToValue(RexxObjectPtr a1, ValueDescriptor *a2) { return functions->ObjectToValue(this, a1, a2); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSizeToObject(size_t a1) { return functions->StringSizeToObject(this, a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToWholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return functions->ObjectToWholeNumber(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToStringSize(RexxObjectPtr a1, size_t *a2) { return functions->ObjectToStringSize(this, a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64ToObject(int64_t a1) { return functions->Int64ToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64ToObject(uint64_t a1) { return functions->UnsignedInt64ToObject(this, a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt64(RexxObjectPtr a1, int64_t *a2) { return functions->ObjectToInt64(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return functions->ObjectToUnsignedInt64(this, a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32ToObject(int32_t a1) { return functions->Int32ToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32ToObject(uint32_t a1) { return functions->UnsignedInt32ToObject(this, a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt32(RexxObjectPtr a1, int32_t *a2) { return functions->ObjectToInt32(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return functions->ObjectToUnsignedInt32(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUintptr(RexxObjectPtr a1, uintptr_t *a2) { return functions->ObjectToUintptr(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToIntptr(RexxObjectPtr a1, intptr_t *a2) { return functions->ObjectToIntptr(this, a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToLogical(RexxObjectPtr a1, logical_t *a2) { return functions->ObjectToLogical(this, a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr LogicalToObject(logical_t a1) { return functions->LogicalToObject(this, a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr DoubleToObject(double a1) { return functions->DoubleToObject(this, a1); }
    /**
     * Makes a Rexx number of the `double` rounded to the given number of significant digits
     * and answers it; a value that is not a number becomes `nan`, `+infinity` or
     * `-infinity`.
     */
    RexxObjectPtr DoubleToObjectWithPrecision(double a1, size_t a2) { return functions->DoubleToObjectWithPrecision(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToDouble(RexxObjectPtr a1, double *a2) { return functions->ObjectToDouble(this, a1, a2); }
    /**
     * Answers the object's string value as a String, the object itself where it is one, or
     * `NULLOBJECT` where getting the string value raises a condition.
     */
    RexxStringObject ObjectToString(RexxObjectPtr a1) { return functions->ObjectToString(this, a1); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING ObjectToStringValue(RexxObjectPtr a1) { return functions->ObjectToStringValue(this, a1); }
    /**
     * Copies the string's bytes from the one-based offset into the buffer, at most the
     * buffer's length, and answers how many it copied: 0 where the offset is 0 or past the
     * end, the buffer is null or the object is not a string.
     */
    size_t StringGet(RexxStringObject a1, size_t a2, POINTER a3, size_t a4) { return functions->StringGet(this, a1, a2, a3, a4); }
    /**
     * Answers the number of bytes in the string, or 0 where the object is not a string.
     */
    size_t StringLength(RexxStringObject a1) { return functions->StringLength(this, a1); }
    /**
     * Answers the address of the string's bytes followed by a NUL, the same address each time
     * for the same string, or `NULL` where the object is not a string. The address stays valid
     * until the call ends, or on an attached thread until it detaches or releases the object's
     * local reference.
     */
    CSTRING StringData(RexxStringObject a1) { return functions->StringData(this, a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject NewString(CSTRING a1, size_t a2) { return functions->NewString(this, a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject NewStringFromAsciiz(CSTRING a1) { return functions->NewStringFromAsciiz(this, a1); }
    /**
     * Answers the string with its ASCII letters in uppercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringUpper(RexxStringObject a1) { return functions->StringUpper(this, a1); }
    /**
     * Answers the string with its ASCII letters in lowercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringLower(RexxStringObject a1) { return functions->StringLower(this, a1); }
    /**
     * Answers 1 (true) where the object is an instance of String itself, and 0 (false) for
     * any other object, an instance of a subclass of String included. See
     * r[native.calls.isstring].
     */
    logical_t IsString(RexxObjectPtr a1) { return functions->IsString(this, a1); }
    /**
     * Makes a String of the given length, its bytes zeros, whose value the extension writes
     * through `BufferStringData` and then sets with `FinishBufferString`.
     */
    RexxBufferStringObject NewBufferString(size_t a1) { return functions->NewBufferString(this, a1); }
    /**
     * Answers the length the buffer string was made with, or the length a `FinishBufferString`
     * gave it once one has; the byte length of any other string; or 0 where the object is not
     * a string.
     */
    size_t BufferStringLength(RexxBufferStringObject a1) { return functions->BufferStringLength(this, a1); }
    /**
     * Answers the address through which the extension writes the buffer string's bytes, or
     * `NULL` where the object is not a string that `NewBufferString` made. The address stays
     * valid until the call ends, or on an attached thread until it detaches or releases the
     * object's local reference.
     */
    POINTER BufferStringData(RexxBufferStringObject a1) { return functions->BufferStringData(this, a1); }
    /**
     * Makes the first given number of bytes written through `BufferStringData`, at most the
     * string's length, its value, and answers the same string. A later call can only shorten
     * it. A string that `NewBufferString` did not make is answered unchanged.
     */
    RexxStringObject FinishBufferString(RexxBufferStringObject a1, size_t a2) { return functions->FinishBufferString(this, a1, a2); }
    /**
     * Stores the object in the directory under the name, replacing any entry it had there. A
     * null name is the null string. See r[native.threads.members].
     */
    void DirectoryPut(RexxDirectoryObject a1, RexxObjectPtr a2, CSTRING a3) { functions->DirectoryPut(this, a1, a2, a3); }
    /**
     * Answers the object the directory holds under the name, or `NULLOBJECT` where it has no
     * entry there. A null name is the null string. See r[native.threads.members].
     */
    RexxObjectPtr DirectoryAt(RexxDirectoryObject a1, CSTRING a2) { return functions->DirectoryAt(this, a1, a2); }
    /**
     * Removes the entry under the name from the directory and answers the object it held, or
     * `NULLOBJECT` where it had none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr DirectoryRemove(RexxDirectoryObject a1, CSTRING a2) { return functions->DirectoryRemove(this, a1, a2); }
    /**
     * Makes a new, empty `Directory`.
     */
    RexxDirectoryObject NewDirectory() { return functions->NewDirectory(this); }
    /**
     * Answers 1 (true) where the object is an instance of `Directory` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsDirectory(RexxObjectPtr a1) { return functions->IsDirectory(this, a1); }
    /**
     * Answers the item at the index of the array, counting from 1, or `NULLOBJECT` where it
     * holds none there. An index of 0 answers `NULLOBJECT` and holds error 93.907, which the
     * caller gets when the call returns. See r[native.threads.members].
     */
    RexxObjectPtr ArrayAt(RexxArrayObject a1, size_t a2) { return functions->ArrayAt(this, a1, a2); }
    /**
     * Stores the object in the array at the index, counting from 1. An index of 0 stores
     * nothing and holds error 93.907, which the caller gets when the call returns. See
     * r[native.threads.members].
     */
    void ArrayPut(RexxArrayObject a1, RexxObjectPtr a2, size_t a3) { functions->ArrayPut(this, a1, a2, a3); }
    /**
     * Puts the object at the index after the highest one that holds an item and answers that
     * index, or 0 where the append fails. See r[native.threads.members].
     */
    size_t ArrayAppend(RexxArrayObject a1, RexxObjectPtr a2) { return functions->ArrayAppend(this, a1, a2); }
    /**
     * Appends a string made of the given number of bytes at the address, as `ArrayAppend`
     * does, and answers its index. A `NULL` address with a nonzero length appends nothing
     * and answers 0. See r[native.threads.members].
     */
    size_t ArrayAppendString(RexxArrayObject a1, CSTRING a2, size_t a3) { return functions->ArrayAppendString(this, a1, a2, a3); }
    /**
     * Answers the number of places the array has, empty ones included. For an object that is
     * not an array it answers 0 and holds error 97.1.
     */
    size_t ArraySize(RexxArrayObject a1) { return functions->ArraySize(this, a1); }
    /**
     * Answers the number of items the array holds, empty places not counted. For an object
     * that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayItems(RexxArrayObject a1) { return functions->ArrayItems(this, a1); }
    /**
     * Answers the number of dimensions of the array, and 1 for an array that has none yet. For
     * an object that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayDimension(RexxArrayObject a1) { return functions->ArrayDimension(this, a1); }
    /**
     * Makes an array of one dimension with the given size and no items. A size above
     * 100000000000000000 holds error 93.959, and one that cannot be allocated holds error 5,
     * each raised in the caller when the call returns; the call then answers `NULLOBJECT`.
     */
    RexxArrayObject NewArray(size_t a1) { return functions->NewArray(this, a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject ArrayOfOne(RexxObjectPtr a1) { return functions->ArrayOfOne(this, a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfTwo(RexxObjectPtr a1, RexxObjectPtr a2) { return functions->ArrayOfTwo(this, a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject ArrayOfThree(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return functions->ArrayOfThree(this, a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfFour(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return functions->ArrayOfFour(this, a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the object is an instance of `Array` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsArray(RexxObjectPtr a1) { return functions->IsArray(this, a1); }
    /**
     * Answers the address of the buffer's bytes, which the extension may read and write
     * while the buffer lives, or `NULL` where the object is not a buffer.
     */
    POINTER BufferData(RexxBufferObject a1) { return functions->BufferData(this, a1); }
    /**
     * Answers the number of bytes the buffer holds, or 0 where the object is not a buffer.
     */
    size_t BufferLength(RexxBufferObject a1) { return functions->BufferLength(this, a1); }
    /**
     * Makes a `Buffer` that holds the given number of bytes, all of them zero. Where it cannot
     * allocate them, the process aborts.
     */
    RexxBufferObject NewBuffer(wholenumber_t a1) { return functions->NewBuffer(this, a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Buffer` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsBuffer(RexxObjectPtr a1) { return functions->IsBuffer(this, a1); }
    /**
     * Answers the address the `Pointer` object holds, or `NULL` for any other object.
     */
    POINTER PointerValue(RexxPointerObject a1) { return functions->PointerValue(this, a1); }
    /**
     * Makes a `Pointer` object that holds the address.
     */
    RexxPointerObject NewPointer(POINTER a1) { return functions->NewPointer(this, a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Pointer` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsPointer(RexxObjectPtr a1) { return functions->IsPointer(this, a1); }
    /**
     * Answers the item of the supplier's current entry, or `.nil` where that place is empty.
     * Past the last entry it answers `NULLOBJECT` and holds error 93.937, which the caller
     * gets when the call returns.
     */
    RexxObjectPtr SupplierItem(RexxSupplierObject a1) { return functions->SupplierItem(this, a1); }
    /**
     * Answers the index of the supplier's current entry, or `.nil` where that place in the
     * indexes is empty, as it is where the supplier has more items than indexes. Past the last
     * entry it answers `NULLOBJECT` and holds error 93.937, which the caller gets when the
     * call returns.
     */
    RexxObjectPtr SupplierIndex(RexxSupplierObject a1) { return functions->SupplierIndex(this, a1); }
    /**
     * Answers 1 (true) where the supplier is at an entry, and 0 (false) where it has moved
     * past its last one.
     */
    logical_t SupplierAvailable(RexxSupplierObject a1) { return functions->SupplierAvailable(this, a1); }
    /**
     * Moves the supplier to its next entry. Past the last entry it holds error 93.937, which
     * the caller gets when the call returns.
     */
    void SupplierNext(RexxSupplierObject a1) { functions->SupplierNext(this, a1); }
    /**
     * Makes a supplier whose entries are the places of the first array, each with the item
     * of the second array at the same place as its index.
     */
    RexxSupplierObject NewSupplier(RexxArrayObject a1, RexxArrayObject a2) { return functions->NewSupplier(this, a1, a2); }
    /**
     * Makes a new, empty stem with the name given, or with the null string as its name where
     * the name is `NULL`.
     */
    RexxStemObject NewStem(CSTRING a1) { return functions->NewStem(this, a1); }
    /**
     * Stores the object in the stem under the tail, which is used as written and not
     * upper-cased. A null tail is the null string. See r[native.threads.members].
     */
    void SetStemElement(RexxStemObject a1, CSTRING a2, RexxObjectPtr a3) { functions->SetStemElement(this, a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail, used as written, or `NULLOBJECT` where
     * it holds none there, even where the stem has a default. A null tail is the null string.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemElement(RexxStemObject a1, CSTRING a2) { return functions->GetStemElement(this, a1, a2); }
    /**
     * Removes the object the stem holds under the tail, used as written. A null tail is the
     * null string. See r[native.threads.members].
     */
    void DropStemElement(RexxStemObject a1, CSTRING a2) { functions->DropStemElement(this, a1, a2); }
    /**
     * Stores the object in the stem under the tail that the index spells as a decimal whole
     * number. See r[native.threads.members].
     */
    void SetStemArrayElement(RexxStemObject a1, size_t a2, RexxObjectPtr a3) { functions->SetStemArrayElement(this, a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail that the index spells as a decimal
     * whole number, or `NULLOBJECT` where it holds none there.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemArrayElement(RexxStemObject a1, size_t a2) { return functions->GetStemArrayElement(this, a1, a2); }
    /**
     * Removes the object the stem holds under the tail that the index spells as a decimal
     * whole number. See r[native.threads.members].
     */
    void DropStemArrayElement(RexxStemObject a1, size_t a2) { functions->DropStemArrayElement(this, a1, a2); }
    /**
     * Answers a new `Directory` with an entry for each tail of the stem that holds an
     * object, the tail as its index. The default is not in it.
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetAllStemElements(RexxStemObject a1) { return functions->GetAllStemElements(this, a1); }
    /**
     * Answers the stem's default value, or the stem's name where it has no default.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemValue(RexxStemObject a1) { return functions->GetStemValue(this, a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Stem` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsStem(RexxObjectPtr a1) { return functions->IsStem(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, in the caller once the call returns, replacing any condition the call
     * holds. The call's result is not delivered. A number that names no error raises 98.941
     * instead. See r[native.calls.raise].
     */
    void RaiseException0(size_t a1) { functions->RaiseException0(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException1(size_t a1, RexxObjectPtr a2) { functions->RaiseException1(this, a1, a2); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException2(size_t a1, RexxObjectPtr a2, RexxObjectPtr a3) { functions->RaiseException2(this, a1, a2, a3); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the items of the
     * array as its substitutions, in the caller once the call returns, replacing any condition
     * the call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException(size_t a1, RexxArrayObject a2) { functions->RaiseException(this, a1, a2); }
    /**
     * Raises the condition the name gives, in any case, with the description, additional
     * object and result, at the calling clause once the call has delivered its result. A
     * `SYNTAX` name raises error 93.984 instead (r[native.calls.condition.syntax]), and a
     * description, additional object or result handle the call does not hold raises 93.911.
     * See r[native.calls.condition].
     */
    void RaiseCondition(CSTRING a1, RexxStringObject a2, RexxObjectPtr a3, RexxObjectPtr a4) { functions->RaiseCondition(this, a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the call holds a condition, such as one a message it sent
     * raised, and 0 (false) otherwise. See r[native.calls.send].
     */
    logical_t CheckCondition() { return functions->CheckCondition(this); }
    /**
     * Answers the condition object, a `Directory`, of the condition the call holds, or
     * `NULLOBJECT` where it holds none. See r[native.calls.send].
     */
    RexxDirectoryObject GetConditionInfo() { return functions->GetConditionInfo(this); }
    /**
     * Fills the `RexxCondition` record from the condition object's entries, giving the
     * description only where `IsString` counts it a string and the additional object only
     * where it is exactly an `Array`. Its `code` is the error's major number times 1000 plus
     * its minor number, and for `SYNTAX` its `rc` is the major number. See
     * r[native.calls.deviation.173].
     */
    void DecodeConditionInfo(RexxDirectoryObject a1, RexxCondition *a2) { functions->DecodeConditionInfo(this, a1, a2); }
    /**
     * Discards the condition the call holds, so that it is not raised in the caller when the
     * call returns. See r[native.calls.send.cleared].
     */
    void ClearCondition() { functions->ClearCondition(this); }
    /**
     * Writes the error report of the `SYNTAX` condition the call holds to the trace output
     * and answers the error's major number. Answers 0 where the call holds no condition or
     * one other than `SYNTAX`.
     */
    wholenumber_t DisplayCondition() { return functions->DisplayCondition(this); }
    /**
     * Answers the address of the `MutableBuffer`'s bytes, writable up to its capacity, or
     * `NULL` where the object is no `MutableBuffer`.
     */
    POINTER MutableBufferData(RexxMutableBufferObject a1) { return functions->MutableBufferData(this, a1); }
    /**
     * Answers the length of the `MutableBuffer`'s data, or 0 where the object is no
     * `MutableBuffer`.
     */
    size_t MutableBufferLength(RexxMutableBufferObject a1) { return functions->MutableBufferLength(this, a1); }
    /**
     * Sets the length of the `MutableBuffer`'s data, capped at its capacity, and answers the
     * length set, or 0 where the object is no `MutableBuffer`. Where the length grows, the new
     * bytes are set to NUL, including any that were written through `MutableBufferData` first.
     */
    size_t SetMutableBufferLength(RexxMutableBufferObject a1, size_t a2) { return functions->SetMutableBufferLength(this, a1, a2); }
    /**
     * Makes an empty `MutableBuffer` whose capacity is the size given and answers it. Where
     * that room cannot be reserved it answers a buffer of capacity 0, with no condition, so
     * check `MutableBufferCapacity` before writing.
     */
    RexxMutableBufferObject NewMutableBuffer(wholenumber_t a1) { return functions->NewMutableBuffer(this, a1); }
    /**
     * Answers 1 (true) where the object is an instance of `MutableBuffer` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsMutableBuffer(RexxObjectPtr a1) { return functions->IsMutableBuffer(this, a1); }
    /**
     * Answers the capacity of the `MutableBuffer`, the bytes it can hold without growing, or
     * 0 where the object is no `MutableBuffer`.
     */
    size_t MutableBufferCapacity(RexxMutableBufferObject a1) { return functions->MutableBufferCapacity(this, a1); }
    /**
     * Grows the `MutableBuffer`'s capacity to hold at least the size given, leaving it as it
     * is where it is already that large, and answers the address of its bytes afterwards, or
     * `NULL` where the object is no `MutableBuffer`. Where the room cannot be reserved the
     * capacity stays as it was and the address is still answered, so check
     * `MutableBufferCapacity` before writing.
     */
    POINTER SetMutableBufferCapacity(RexxMutableBufferObject a1, size_t a2) { return functions->SetMutableBufferCapacity(this, a1, a2); }
    /**
     * Answers the name of the variable the `VariableReference` stands for.
     */
    RexxStringObject VariableReferenceName(RexxVariableReferenceObject a1) { return functions->VariableReferenceName(this, a1); }
    /**
     * Answers the value of the variable the `VariableReference` stands for.
     */
    RexxObjectPtr VariableReferenceValue(RexxVariableReferenceObject a1) { return functions->VariableReferenceValue(this, a1); }
    /**
     * Assigns the object to the variable the `VariableReference` stands for.
     */
    void SetVariableReferenceValue(RexxVariableReferenceObject a1, RexxObjectPtr a2) { functions->SetVariableReferenceValue(this, a1, a2); }
    /**
     * Answers 1 (true) where the object is an instance of `VariableReference` itself, not of
     * a subclass, and 0 (false) otherwise.
     */
    logical_t IsVariableReference(RexxObjectPtr a1) { return functions->IsVariableReference(this, a1); }
    /**
     * Stores the object in the `StringTable` under the index the string gives, replacing any
     * item there. A null name is the null string. See r[native.threads.members].
     */
    void StringTablePut(RexxStringTableObject a1, RexxObjectPtr a2, CSTRING a3) { functions->StringTablePut(this, a1, a2, a3); }
    /**
     * Answers the item the `StringTable` holds under the index the string gives, or
     * `NULLOBJECT` where it holds none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableAt(RexxStringTableObject a1, CSTRING a2) { return functions->StringTableAt(this, a1, a2); }
    /**
     * Removes the entry under the index the string gives from the `StringTable` and answers
     * its item, or `NULLOBJECT` where there is none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableRemove(RexxStringTableObject a1, CSTRING a2) { return functions->StringTableRemove(this, a1, a2); }
    /**
     * Makes an empty `StringTable` and answers it.
     */
    RexxStringTableObject NewStringTable() { return functions->NewStringTable(this); }
    /**
     * Answers 1 (true) where the object is an instance of `StringTable` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsStringTable(RexxObjectPtr a1) { return functions->IsStringTable(this, a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, starting the method search at the scope
     * class as `~name:scope` does, and answers its result, or `NULLOBJECT` where there is none
     * or a condition was raised or thrown. A null name, or an argument array that is null or
     * not an `Array`, sends nothing and answers `NULLOBJECT`. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessageScoped(RexxObjectPtr a1, CSTRING a2, RexxClassObject a3, RexxArrayObject a4) { return functions->SendMessageScoped(this, a1, a2, a3, a4); }
    /**
     * Answers the interpreter instance the thread context belongs to, the same for every
     * activity of that interpreter. See r[native.threads.instance].
     */
    RexxInstance *GetInterpreterInstance() { return functions->GetInterpreterInstance(this); }
    /**
     * Raises the condition the condition object, a `Directory`, describes, at the calling
     * clause once the call returns, keeping the object's other entries in the condition object
     * it gets. A null handle or one the call does not hold raises 93.911, an object that is
     * not exactly a `Directory` raises 93.948, and one that describes no condition raises
     * 93.983. See r[native.calls.condition-object] and
     * r[native.calls.condition-object.checks].
     */
    void RaiseConditionObject(RexxDirectoryObject a1) { functions->RaiseConditionObject(this, a1); }
    /**
     * Throws the condition the condition object, a `Directory`, describes, as `Throw` does,
     * but returns: the routine goes on and the condition is thrown when it returns. An object
     * that fails the checks of `RaiseConditionObject` raises that error, not thrown. Available
     * from `THREAD_INTERFACE_VERSION_5_3_0`. See r[native.calls.throw-object].
     */
    void ThrowObject(RexxDirectoryObject a1) { functions->ThrowObject(this, a1); }
    /**
     * Answers the address the object's `CSELF` variable holds, a `Pointer`'s value or a
     * `Buffer`'s data, looking in the variables of the scope class and then of the scopes
     * after it in the object's class order, mixins included, and stopping at the first that
     * has a `CSELF` variable. Answers `NULL` where none has one, or the one found holds
     * neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1, RexxObjectPtr a2) { return functions->ObjectToCSelfScoped(this, a1, a2); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumber(wholenumber_t a1) { return functions->WholeNumberToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr Uintptr(uintptr_t a1) { return functions->UintptrToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr Intptr(intptr_t a1) { return functions->IntptrToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSize(size_t a1) { return functions->StringSizeToObject(this, a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t WholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return functions->ObjectToWholeNumber(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t StringSize(RexxObjectPtr a1, size_t *a2) { return functions->ObjectToStringSize(this, a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64(int64_t a1) { return functions->Int64ToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64(uint64_t a1) { return functions->UnsignedInt64ToObject(this, a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int64(RexxObjectPtr a1, int64_t *a2) { return functions->ObjectToInt64(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return functions->ObjectToUnsignedInt64(this, a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32(int32_t a1) { return functions->Int32ToObject(this, a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32(uint32_t a1) { return functions->UnsignedInt32ToObject(this, a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int32(RexxObjectPtr a1, int32_t *a2) { return functions->ObjectToInt32(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return functions->ObjectToUnsignedInt32(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Uintptr(RexxObjectPtr a1, uintptr_t *a2) { return functions->ObjectToUintptr(this, a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Intptr(RexxObjectPtr a1, intptr_t *a2) { return functions->ObjectToIntptr(this, a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t Logical(RexxObjectPtr a1, logical_t *a2) { return functions->ObjectToLogical(this, a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr Logical(logical_t a1) { return functions->LogicalToObject(this, a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr Double(double a1) { return functions->DoubleToObject(this, a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Double(RexxObjectPtr a1, double *a2) { return functions->ObjectToDouble(this, a1, a2); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING CString(RexxObjectPtr a1) { return functions->ObjectToStringValue(this, a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject String(CSTRING a1, size_t a2) { return functions->NewString(this, a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject String(CSTRING a1) { return functions->NewStringFromAsciiz(this, a1); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject CString(CSTRING a1) { return functions->NewStringFromAsciiz(this, a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject Array(RexxObjectPtr a1) { return functions->ArrayOfOne(this, a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2) { return functions->ArrayOfTwo(this, a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return functions->ArrayOfThree(this, a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return functions->ArrayOfFour(this, a1, a2, a3, a4); }
    /**
     * The `.nil` object.
     */
    RexxObjectPtr Nil() { return functions->RexxNil; }
    /**
     * The `.true` object, the string `1`.
     */
    RexxObjectPtr True() { return functions->RexxTrue; }
    /**
     * The `.false` object, the string `0`.
     */
    RexxObjectPtr False() { return functions->RexxFalse; }
    /**
     * The null string, the string of length 0.
     */
    RexxStringObject NullString() { return functions->RexxNullString; }
    /**
     * Answers the version of the interpreter, `REXX_CURRENT_INTERPRETER_VERSION`, in the
     * form `0x00xxyyzz`. See r[native.header.versions].
     */
    size_t InterpreterVersion() { return instance->InterpreterVersion(); }
    /**
     * Answers the language level the interpreter implements, `REXX_CURRENT_LANGUAGE_LEVEL`,
     * in the form `0x0000mmnn`. See r[native.header.versions].
     */
    size_t LanguageLevel() { return instance->LanguageLevel(); }
    /**
     * Makes the handler, of type `DIRECT_COMMAND_ENVIRONMENT` or
     * `REDIRECTING_COMMAND_ENVIRONMENT`, run the commands sent to the environment name, in any
     * case, in place of the one it had. Any other type, a null name or a null handler
     * registers nothing. See r[native.handlers.add].
     */
    void AddCommandEnvironment(const char *a1, REXXPFN a2, int a3) { instance->AddCommandEnvironment(a1, a2, a3); }
    /**
     * Adds the handler as `AddCommandEnvironment` does, but over the one in use under the
     * name, which `.CommandHandler~deregister` uncovers again. Answers `true` where it was
     * added, and `false` otherwise. See r[native.handlers.add].
     */
    logical_t StackCommandEnvironment(const char *a1, REXXPFN a2, int a3) { return instance->StackCommandEnvironment(a1, a2, a3); }
    /**
     * The pointer the `APPLICATION_DATA` option of `RexxCreateInterpreter`
     * gave the instance, or null where it gave none.
     */
    POINTER GetApplicationData() { return instance->applicationData; }
#endif
};

/**
 * `RexxMethodContext_`.
 */
struct RexxMethodContext_ {
    /**
     * The thread context of the thread the method runs on, set by the interpreter. The
     * context's thread context methods call through it.
     */
    RexxThreadContext *threadContext;
    /**
     * The method context's interface table, set by the interpreter. Most C++ methods of the
     * context call a member of this table, not always the one of the same name. See
     * r[native.header.context-methods].
     */
    MethodContextInterface *functions;
    /**
     * The descriptor array of the running call, the result in element 0 and then one
     * per declared parameter, set by the interpreter while the entry runs and NULL
     * otherwise. `argumentExists` reads it.
     */
    ValueDescriptor *arguments;
#ifdef __cplusplus
    /**
     * Answers the method's arguments as an `Array`, an omitted argument an empty slot. Every
     * call answers the same array.
     */
    RexxArrayObject GetArguments() { return functions->GetArguments(this); }
    /**
     * Answers the method's argument at the index, counting from 1, or `NULLOBJECT` where
     * that argument was omitted or the index is 0 or past the last argument.
     */
    RexxObjectPtr GetArgument(size_t a1) { return functions->GetArgument(this, a1); }
    /**
     * Answers the name of the message that ran the method, as a `CSTRING` that stays valid
     * at least until the method returns. See r[native.calls.method].
     */
    CSTRING GetMessageName() { return functions->GetMessageName(this); }
    /**
     * Answers the `Method` object that is running.
     */
    RexxMethodObject GetMethod() { return functions->GetMethod(this); }
    /**
     * Answers the method's receiver, the object the message was sent to. See
     * r[native.calls.method].
     */
    RexxObjectPtr GetSelf() { return functions->GetSelf(this); }
    /**
     * Answers the class the method sees as its superclass: the scope that follows the
     * method's own in the receiver's method search, or `.nil` where none follows.
     */
    RexxClassObject GetSuper() { return functions->GetSuper(this); }
    /**
     * Answers the method's scope, the class whose definition holds the method. See
     * r[native.calls.method].
     */
    RexxObjectPtr GetScope() { return functions->GetScope(this); }
    /**
     * Assigns the value to the object variable the name gives, in any case, in the method's
     * scope. A `NULLOBJECT` value, or a handle the call does not hold, drops the variable. On
     * a stem name, a value that is not a stem makes a new stem with that value as its default,
     * and `NULLOBJECT` leaves an empty stem. A compound name, or one that starts with a digit
     * or a period, is ignored. See r[native.calls.method].
     */
    void SetObjectVariable(CSTRING a1, RexxObjectPtr a2) { functions->SetObjectVariable(this, a1, a2); }
    /**
     * Answers the value of the object variable the name gives, in any case, in the method's
     * scope, or `NULLOBJECT` where it has none. A stem name always answers a stem, made and
     * assigned on the first read. A compound name, or one that starts with a digit or a
     * period, is ignored and answers `NULLOBJECT`. See r[native.calls.method].
     */
    RexxObjectPtr GetObjectVariable(CSTRING a1) { return functions->GetObjectVariable(this, a1); }
    /**
     * Drops the object variable the name gives, in any case, in the method's scope. A stem
     * variable is left holding a new empty stem. A compound name, or one that starts with a
     * digit or a period, is ignored.
     */
    void DropObjectVariable(CSTRING a1) { functions->DropObjectVariable(this, a1); }
    /**
     * Sends a message and answers its result, or `NULLOBJECT` where there is none. A null
     * object, name or argument array stands for the method's own receiver, message name or
     * arguments, and a class as the scope selects the method as `~name:class` does.
     */
    RexxObjectPtr ForwardMessage(RexxObjectPtr a1, CSTRING a2, RexxClassObject a3, RexxArrayObject a4) { return functions->ForwardMessage(this, a1, a2, a3, a4); }
    /**
     * Reserves the receiver's guard lock for the method's scope, as `GUARD ON` does, waiting
     * while another thread holds it. Does nothing where the method holds it already.
     */
    void SetGuardOn() { functions->SetGuardOn(this); }
    /**
     * Releases the receiver's guard lock for the method's scope, as `GUARD OFF` does. Does
     * nothing where the method does not hold it.
     */
    void SetGuardOff() { functions->SetGuardOff(this); }
    /**
     * Answers the class the name, in any case, names in the package that defines the
     * method's scope, or `NULLOBJECT` where it names no class.
     */
    RexxClassObject FindContextClass(CSTRING a1) { return functions->FindContextClass(this, a1); }
    /**
     * Answers the C pointer the receiver keeps in its `CSELF` object variable, looked up
     * from the method's scope upward: a `Pointer`'s value or a `Buffer`'s data. Answers
     * `NULL` where there is none.
     */
    POINTER GetCSelf() { return functions->GetCSelf(this); }
    /**
     * Allocates a block of the given number of bytes that the receiver keeps until it is
     * freed, and answers its address.
     */
    POINTER AllocateObjectMemory(size_t a1) { return functions->AllocateObjectMemory(this, a1); }
    /**
     * Frees a block that `AllocateObjectMemory` or `ReallocateObjectMemory` answered for the
     * receiver. An address the receiver did not allocate is ignored.
     */
    void FreeObjectMemory(POINTER a1) { functions->FreeObjectMemory(this, a1); }
    /**
     * Resizes a block the receiver allocated: answers the same address where the size is not
     * larger, else a new block holding the old bytes, the old one freed. Answers `NULL` for
     * an address the receiver did not allocate.
     */
    POINTER ReallocateObjectMemory(POINTER a1, size_t a2) { return functions->ReallocateObjectMemory(this, a1, a2); }
    /**
     * Answers a `VariableReference` to the object variable the name gives, in any case, in the
     * method's scope, or `NULLOBJECT` where the name is no simple or stem variable name.
     */
    RexxVariableReferenceObject GetObjectVariableReference(CSTRING a1) { return functions->GetObjectVariableReference(this, a1); }
    /**
     * Waits until the object variable the name gives is assigned, then holds the receiver's
     * guard lock and answers the variable's value, or `NULLOBJECT` where it has none. A name
     * that is no simple or stem name answers `NULLOBJECT` at once.
     */
    RexxObjectPtr SetGuardOnWhenUpdated(CSTRING a1) { return functions->SetGuardOnWhenUpdated(this, a1); }
    /**
     * Releases the receiver's guard lock, waits until the object variable the name gives is
     * assigned, and answers its value, or `NULLOBJECT` where it has none. A name that is no
     * simple or stem name answers `NULLOBJECT` at once.
     */
    RexxObjectPtr SetGuardOffWhenUpdated(CSTRING a1) { return functions->SetGuardOffWhenUpdated(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, as `RaiseException0` does, but the call does not return: the method's
     * code after it does not run. Only the thread that runs the call may call it: from another
     * thread it does nothing and returns, and the call raises 98.983 once it returns. See
     * r[native.threads.context.deviation.19].
     */
    void ThrowException0(size_t a1) { functions->ThrowException0(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, as `RaiseException1` does, but the call does not return: the
     * method's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void ThrowException1(size_t a1, RexxObjectPtr a2) { functions->ThrowException1(this, a1, a2); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, as `RaiseException2` does, but the call does not return: the
     * method's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void ThrowException2(size_t a1, RexxObjectPtr a2, RexxObjectPtr a3) { functions->ThrowException2(this, a1, a2, a3); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
     * items as its substitutions, as `RaiseException` does, but the call does not return: the
     * method's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void ThrowException(size_t a1, RexxArrayObject a2) { functions->ThrowException(this, a1, a2); }
    /**
     * Raises the condition the name gives, with the description, additional object and result
     * where given, as `RaiseCondition` does, but the call does not return. The result, where
     * given, is what the method answers; where none is given it answers nothing. A `SYNTAX`
     * name raises error 93.984 instead. See r[native.calls.condition.syntax]. Only the thread
     * that runs the call may call it: from another thread it does nothing and returns, and the
     * call raises 98.983 once it returns. See r[native.threads.context.deviation.19].
     */
    void ThrowCondition(CSTRING a1, RexxStringObject a2, RexxObjectPtr a3, RexxObjectPtr a4) { functions->ThrowCondition(this, a1, a2, a3, a4); }
    /**
     * Throws the condition the name gives, with the RC, description and additional object
     * where given, at the clause that sent the message, and does not return. Available from
     * `METHOD_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
     * r[native.calls.throw] and r[native.calls.throw.arguments]. Only the thread that runs the
     * call may call it: from another thread it does nothing and returns, and the call raises
     * 98.983 once it returns. See r[native.threads.context.deviation.19].
     */
    void Throw(CSTRING a1, RexxObjectPtr a2, RexxStringObject a3, RexxObjectPtr a4) { functions->Throw(this, a1, a2, a3, a4); }
    /**
     * Holds the object until `ReleaseGlobalReference` releases it, so that its handle stays
     * valid in later native calls, and answers that handle, or `NULLOBJECT` where the handle
     * names no object. Each request adds a hold: an object requested twice answers the same
     * handle and stays held until it has been released twice.
     */
    RexxObjectPtr RequestGlobalReference(RexxObjectPtr a1) { return threadContext->RequestGlobalReference(a1); }
    /**
     * Releases one hold that `RequestGlobalReference` took; once each request has been
     * released, the object can be collected when nothing else holds it. The handle still
     * names the object until it is collected. A handle that names no global reference is
     * ignored.
     */
    void ReleaseGlobalReference(RexxObjectPtr a1) { threadContext->ReleaseGlobalReference(a1); }
    /**
     * Drops the local reference that keeps the object alive, so that it can be collected once
     * nothing else holds it. The handle still names the object until it is collected. On an
     * attached thread's context it also drops the copies made for the object, so an address
     * that `StringData`, `ObjectToStringValue` or `BufferStringData` answered for it is no
     * longer valid.
     */
    void ReleaseLocalReference(RexxObjectPtr a1) { threadContext->ReleaseLocalReference(a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, and answers its result, or `NULLOBJECT`
     * where there is none or a condition was raised or thrown. A null array, or an object that
     * is not an `Array`, sends nothing and answers `NULLOBJECT` with no condition. See
     * r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage(RexxObjectPtr a1, CSTRING a2, RexxArrayObject a3) { return threadContext->SendMessage(a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with no arguments and
     * answers its result, or `NULLOBJECT` where there is none or a condition was raised or
     * thrown. See r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage0(RexxObjectPtr a1, CSTRING a2) { return threadContext->SendMessage0(a1, a2); }
    /**
     * Sends the message named by the string, in any case, to the object with one argument,
     * omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where there is
     * none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage1(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3) { return threadContext->SendMessage1(a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with two arguments,
     * each omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage2(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->SendMessage2(a1, a2, a3, a4); }
    /**
     * Answers the directory that `.local` names.
     */
    RexxDirectoryObject GetLocalEnvironment() { return threadContext->GetLocalEnvironment(); }
    /**
     * Answers the directory that `.environment` names.
     */
    RexxDirectoryObject GetGlobalEnvironment() { return threadContext->GetGlobalEnvironment(); }
    /**
     * Answers whether the object is an instance of the class, as the built-in `isInstanceOf`
     * method decides (an override does not run), and `false` where the handle names no object.
     * A handle that is not a class answers `false` and holds error 88.914, which the caller
     * gets when the call returns. See r[native.threads.members].
     */
    logical_t IsInstanceOf(RexxObjectPtr a1, RexxClassObject a2) { return threadContext->IsInstanceOf(a1, a2); }
    /**
     * Answers whether the object is an instance of the class that the name names, found as
     * `FindClass` finds it, and `false` where the name names no class.
     * See r[native.threads.members].
     */
    logical_t IsOfType(RexxObjectPtr a1, CSTRING a2) { return threadContext->IsOfType(a1, a2); }
    /**
     * Answers whether the object has a method for the name, in any case, as the built-in
     * `hasMethod` method decides (an override does not run). See r[native.threads.members].
     */
    logical_t HasMethod(RexxObjectPtr a1, CSTRING a2) { return threadContext->HasMethod(a1, a2); }
    /**
     * Loads the package that the name resolves to by the program search, runs its prologue
     * and answers it, or `NULLOBJECT` where loading raised a condition. A package already
     * loaded under the name is answered again without loading it anew.
     */
    RexxPackageObject LoadPackage(CSTRING a1) { return threadContext->LoadPackage(a1); }
    /**
     * Loads a package from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition. A package
     * already loaded under the name is answered as it is.
     */
    RexxPackageObject LoadPackageFromData(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->LoadPackageFromData(a1, a2, a3); }
    /**
     * Loads the native library of the given name, as a package's `loadLibrary` method does,
     * and answers `true` where it is loaded, or `false` where it is not found or its version
     * check or loader raised a condition. A library already loaded is not loaded again. Where
     * the loader leaves by a `Throw` member, this call does not return either, and the calling
     * extension is left too.
     */
    logical_t LoadLibrary(CSTRING a1) { return threadContext->LoadLibrary(a1); }
    /**
     * Registers the package entry as the native library of the given name, running its loader,
     * and answers `true`. Answers `false` where a library of that name is held already, the
     * entry is null, or its version check or loader raised a condition. Where the loader
     * leaves by a `Throw` member, this call does not return either, and the calling extension
     * is left too.
     */
    logical_t RegisterLibrary(CSTRING a1, RexxPackageEntry *a2) { return threadContext->RegisterLibrary(a1, a2); }
    /**
     * Answers the class that the name, in any case, names in the context of the running
     * native call, or `NULLOBJECT` where it names no class.
     */
    RexxClassObject FindClass(CSTRING a1) { return threadContext->FindClass(a1); }
    /**
     * Answers the class that the name, in any case, names in the package, as the built-in
     * `findClass` method of a package finds it, or `NULLOBJECT` where it finds no class. An
     * object that is not a `Package` answers `NULLOBJECT` and holds error 97.1. See
     * r[native.threads.members].
     */
    RexxClassObject FindPackageClass(RexxPackageObject a1, CSTRING a2) { return threadContext->FindPackageClass(a1, a2); }
    /**
     * Answers a table of the routines that the package holds, public or not, by name, as the
     * built-in `routines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageRoutines(RexxPackageObject a1) { return threadContext->GetPackageRoutines(a1); }
    /**
     * Answers a table of the public routines of the package, by name, as the built-in
     * `publicRoutines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicRoutines(RexxPackageObject a1) { return threadContext->GetPackagePublicRoutines(a1); }
    /**
     * Answers a table of the classes that the package holds, public or not, by name, as the
     * built-in `classes` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageClasses(RexxPackageObject a1) { return threadContext->GetPackageClasses(a1); }
    /**
     * Answers a table of the public classes of the package, by name, as the built-in
     * `publicClasses` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicClasses(RexxPackageObject a1) { return threadContext->GetPackagePublicClasses(a1); }
    /**
     * Answers a table of the methods that the package defines outside any class, by name, as
     * the built-in `definedMethods` method of a package answers it (an override does not run).
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetPackageMethods(RexxPackageObject a1) { return threadContext->GetPackageMethods(a1); }
    /**
     * Runs the routine with the items of the array as its arguments, or with none for a null
     * array, and answers its result, or `NULLOBJECT` where there is none or a condition was
     * raised or thrown. See r[native.calls.send.thrown].
     */
    RexxObjectPtr CallRoutine(RexxRoutineObject a1, RexxArrayObject a2) { return threadContext->CallRoutine(a1, a2); }
    /**
     * Runs the program file that the name resolves to, with the items of the array as its
     * arguments, or with none for a null array, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised, such as error 3.901 where no program is found.
     * An argument array that is not an `Array` runs nothing.
     */
    RexxObjectPtr CallProgram(CSTRING a1, RexxArrayObject a2) { return threadContext->CallProgram(a1, a2); }
    /**
     * Makes a `Method` from the source text of the given length under the given name and
     * answers it, or `NULLOBJECT` where compiling it raised a condition.
     */
    RexxMethodObject NewMethod(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->NewMethod(a1, a2, a3); }
    /**
     * Makes a `Routine` from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition.
     */
    RexxRoutineObject NewRoutine(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->NewRoutine(a1, a2, a3); }
    /**
     * Answers whether the object is a `Routine`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsRoutine(RexxObjectPtr a1) { return threadContext->IsRoutine(a1); }
    /**
     * Answers whether the object is a `Method`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsMethod(RexxObjectPtr a1) { return threadContext->IsMethod(a1); }
    /**
     * Answers the package of the routine, as the routine's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetRoutinePackage(RexxRoutineObject a1) { return threadContext->GetRoutinePackage(a1); }
    /**
     * Answers the package of the method, as the method's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetMethodPackage(RexxMethodObject a1) { return threadContext->GetMethodPackage(a1); }
    /**
     * Answers the address that a `Pointer` or a `Buffer` in the object's `CSELF` variable
     * holds, or `NULL` where the object has no `CSELF` variable or it holds neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1) { return threadContext->ObjectToCSelf(a1); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumberToObject(wholenumber_t a1) { return threadContext->WholeNumberToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr UintptrToObject(uintptr_t a1) { return threadContext->UintptrToObject(a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr IntptrToObject(intptr_t a1) { return threadContext->IntptrToObject(a1); }
    /**
     * Converts the descriptor's value, read as its type, to an object as a routine's result
     * of that type is converted. Answers `NULLOBJECT` where the descriptor is null, its type
     * is special, optional or unknown, or it holds a null object or `CSTRING`.
     */
    RexxObjectPtr ValueToObject(ValueDescriptor *a1) { return threadContext->ValueToObject(a1); }
    /**
     * Answers an Array of the given number of items, each the object `ValueToObject` makes of
     * the descriptor at that position, with an empty slot where it makes none. A null
     * descriptor pointer with a count other than 0 answers `NULLOBJECT`.
     */
    RexxArrayObject ValuesToObject(ValueDescriptor *a1, size_t a2) { return threadContext->ValuesToObject(a1, a2); }
    /**
     * Converts the object as an argument of the descriptor's type is converted and stores it
     * in the descriptor's value, leaving type and flags. Answers 0 (false), clearing any
     * condition, where it does not convert or the type is special, optional or unknown.
     */
    logical_t ObjectToValue(RexxObjectPtr a1, ValueDescriptor *a2) { return threadContext->ObjectToValue(a1, a2); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSizeToObject(size_t a1) { return threadContext->StringSizeToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToWholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return threadContext->ObjectToWholeNumber(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToStringSize(RexxObjectPtr a1, size_t *a2) { return threadContext->ObjectToStringSize(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64ToObject(int64_t a1) { return threadContext->Int64ToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64ToObject(uint64_t a1) { return threadContext->UnsignedInt64ToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt64(RexxObjectPtr a1, int64_t *a2) { return threadContext->ObjectToInt64(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return threadContext->ObjectToUnsignedInt64(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32ToObject(int32_t a1) { return threadContext->Int32ToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32ToObject(uint32_t a1) { return threadContext->UnsignedInt32ToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt32(RexxObjectPtr a1, int32_t *a2) { return threadContext->ObjectToInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return threadContext->ObjectToUnsignedInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUintptr(RexxObjectPtr a1, uintptr_t *a2) { return threadContext->ObjectToUintptr(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToIntptr(RexxObjectPtr a1, intptr_t *a2) { return threadContext->ObjectToIntptr(a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToLogical(RexxObjectPtr a1, logical_t *a2) { return threadContext->ObjectToLogical(a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr LogicalToObject(logical_t a1) { return threadContext->LogicalToObject(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr DoubleToObject(double a1) { return threadContext->DoubleToObject(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to the given number of significant digits
     * and answers it; a value that is not a number becomes `nan`, `+infinity` or
     * `-infinity`.
     */
    RexxObjectPtr DoubleToObjectWithPrecision(double a1, size_t a2) { return threadContext->DoubleToObjectWithPrecision(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToDouble(RexxObjectPtr a1, double *a2) { return threadContext->ObjectToDouble(a1, a2); }
    /**
     * Answers the object's string value as a String, the object itself where it is one, or
     * `NULLOBJECT` where getting the string value raises a condition.
     */
    RexxStringObject ObjectToString(RexxObjectPtr a1) { return threadContext->ObjectToString(a1); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING ObjectToStringValue(RexxObjectPtr a1) { return threadContext->ObjectToStringValue(a1); }
    /**
     * Copies the string's bytes from the one-based offset into the buffer, at most the
     * buffer's length, and answers how many it copied: 0 where the offset is 0 or past the
     * end, the buffer is null or the object is not a string.
     */
    size_t StringGet(RexxStringObject a1, size_t a2, POINTER a3, size_t a4) { return threadContext->StringGet(a1, a2, a3, a4); }
    /**
     * Answers the number of bytes in the string, or 0 where the object is not a string.
     */
    size_t StringLength(RexxStringObject a1) { return threadContext->StringLength(a1); }
    /**
     * Answers the address of the string's bytes followed by a NUL, the same address each time
     * for the same string, or `NULL` where the object is not a string. The address stays valid
     * until the call ends, or on an attached thread until it detaches or releases the object's
     * local reference.
     */
    CSTRING StringData(RexxStringObject a1) { return threadContext->StringData(a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject NewString(CSTRING a1, size_t a2) { return threadContext->NewString(a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject NewStringFromAsciiz(CSTRING a1) { return threadContext->NewStringFromAsciiz(a1); }
    /**
     * Answers the string with its ASCII letters in uppercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringUpper(RexxStringObject a1) { return threadContext->StringUpper(a1); }
    /**
     * Answers the string with its ASCII letters in lowercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringLower(RexxStringObject a1) { return threadContext->StringLower(a1); }
    /**
     * Answers 1 (true) where the object is an instance of String itself, and 0 (false) for
     * any other object, an instance of a subclass of String included. See
     * r[native.calls.isstring].
     */
    logical_t IsString(RexxObjectPtr a1) { return threadContext->IsString(a1); }
    /**
     * Makes a String of the given length, its bytes zeros, whose value the extension writes
     * through `BufferStringData` and then sets with `FinishBufferString`.
     */
    RexxBufferStringObject NewBufferString(size_t a1) { return threadContext->NewBufferString(a1); }
    /**
     * Answers the length the buffer string was made with, or the length a `FinishBufferString`
     * gave it once one has; the byte length of any other string; or 0 where the object is not
     * a string.
     */
    size_t BufferStringLength(RexxBufferStringObject a1) { return threadContext->BufferStringLength(a1); }
    /**
     * Answers the address through which the extension writes the buffer string's bytes, or
     * `NULL` where the object is not a string that `NewBufferString` made. The address stays
     * valid until the call ends, or on an attached thread until it detaches or releases the
     * object's local reference.
     */
    POINTER BufferStringData(RexxBufferStringObject a1) { return threadContext->BufferStringData(a1); }
    /**
     * Makes the first given number of bytes written through `BufferStringData`, at most the
     * string's length, its value, and answers the same string. A later call can only shorten
     * it. A string that `NewBufferString` did not make is answered unchanged.
     */
    RexxStringObject FinishBufferString(RexxBufferStringObject a1, size_t a2) { return threadContext->FinishBufferString(a1, a2); }
    /**
     * Stores the object in the directory under the name, replacing any entry it had there. A
     * null name is the null string. See r[native.threads.members].
     */
    void DirectoryPut(RexxDirectoryObject a1, RexxObjectPtr a2, CSTRING a3) { threadContext->DirectoryPut(a1, a2, a3); }
    /**
     * Answers the object the directory holds under the name, or `NULLOBJECT` where it has no
     * entry there. A null name is the null string. See r[native.threads.members].
     */
    RexxObjectPtr DirectoryAt(RexxDirectoryObject a1, CSTRING a2) { return threadContext->DirectoryAt(a1, a2); }
    /**
     * Removes the entry under the name from the directory and answers the object it held, or
     * `NULLOBJECT` where it had none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr DirectoryRemove(RexxDirectoryObject a1, CSTRING a2) { return threadContext->DirectoryRemove(a1, a2); }
    /**
     * Makes a new, empty `Directory`.
     */
    RexxDirectoryObject NewDirectory() { return threadContext->NewDirectory(); }
    /**
     * Answers 1 (true) where the object is an instance of `Directory` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsDirectory(RexxObjectPtr a1) { return threadContext->IsDirectory(a1); }
    /**
     * Answers the item at the index of the array, counting from 1, or `NULLOBJECT` where it
     * holds none there. An index of 0 answers `NULLOBJECT` and holds error 93.907, which the
     * caller gets when the call returns. See r[native.threads.members].
     */
    RexxObjectPtr ArrayAt(RexxArrayObject a1, size_t a2) { return threadContext->ArrayAt(a1, a2); }
    /**
     * Stores the object in the array at the index, counting from 1. An index of 0 stores
     * nothing and holds error 93.907, which the caller gets when the call returns. See
     * r[native.threads.members].
     */
    void ArrayPut(RexxArrayObject a1, RexxObjectPtr a2, size_t a3) { threadContext->ArrayPut(a1, a2, a3); }
    /**
     * Puts the object at the index after the highest one that holds an item and answers that
     * index, or 0 where the append fails. See r[native.threads.members].
     */
    size_t ArrayAppend(RexxArrayObject a1, RexxObjectPtr a2) { return threadContext->ArrayAppend(a1, a2); }
    /**
     * Appends a string made of the given number of bytes at the address, as `ArrayAppend`
     * does, and answers its index. A `NULL` address with a nonzero length appends nothing
     * and answers 0. See r[native.threads.members].
     */
    size_t ArrayAppendString(RexxArrayObject a1, CSTRING a2, size_t a3) { return threadContext->ArrayAppendString(a1, a2, a3); }
    /**
     * Answers the number of places the array has, empty ones included. For an object that is
     * not an array it answers 0 and holds error 97.1.
     */
    size_t ArraySize(RexxArrayObject a1) { return threadContext->ArraySize(a1); }
    /**
     * Answers the number of items the array holds, empty places not counted. For an object
     * that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayItems(RexxArrayObject a1) { return threadContext->ArrayItems(a1); }
    /**
     * Answers the number of dimensions of the array, and 1 for an array that has none yet. For
     * an object that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayDimension(RexxArrayObject a1) { return threadContext->ArrayDimension(a1); }
    /**
     * Makes an array of one dimension with the given size and no items. A size above
     * 100000000000000000 holds error 93.959, and one that cannot be allocated holds error 5,
     * each raised in the caller when the call returns; the call then answers `NULLOBJECT`.
     */
    RexxArrayObject NewArray(size_t a1) { return threadContext->NewArray(a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject ArrayOfOne(RexxObjectPtr a1) { return threadContext->ArrayOfOne(a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfTwo(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->ArrayOfTwo(a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject ArrayOfThree(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return threadContext->ArrayOfThree(a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfFour(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->ArrayOfFour(a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the object is an instance of `Array` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsArray(RexxObjectPtr a1) { return threadContext->IsArray(a1); }
    /**
     * Answers the address of the buffer's bytes, which the extension may read and write
     * while the buffer lives, or `NULL` where the object is not a buffer.
     */
    POINTER BufferData(RexxBufferObject a1) { return threadContext->BufferData(a1); }
    /**
     * Answers the number of bytes the buffer holds, or 0 where the object is not a buffer.
     */
    size_t BufferLength(RexxBufferObject a1) { return threadContext->BufferLength(a1); }
    /**
     * Makes a `Buffer` that holds the given number of bytes, all of them zero. Where it cannot
     * allocate them, the process aborts.
     */
    RexxBufferObject NewBuffer(wholenumber_t a1) { return threadContext->NewBuffer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Buffer` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsBuffer(RexxObjectPtr a1) { return threadContext->IsBuffer(a1); }
    /**
     * Answers the address the `Pointer` object holds, or `NULL` for any other object.
     */
    POINTER PointerValue(RexxPointerObject a1) { return threadContext->PointerValue(a1); }
    /**
     * Makes a `Pointer` object that holds the address.
     */
    RexxPointerObject NewPointer(POINTER a1) { return threadContext->NewPointer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Pointer` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsPointer(RexxObjectPtr a1) { return threadContext->IsPointer(a1); }
    /**
     * Answers the item of the supplier's current entry, or `.nil` where that place is empty.
     * Past the last entry it answers `NULLOBJECT` and holds error 93.937, which the caller
     * gets when the call returns.
     */
    RexxObjectPtr SupplierItem(RexxSupplierObject a1) { return threadContext->SupplierItem(a1); }
    /**
     * Answers the index of the supplier's current entry, or `.nil` where that place in the
     * indexes is empty, as it is where the supplier has more items than indexes. Past the last
     * entry it answers `NULLOBJECT` and holds error 93.937, which the caller gets when the
     * call returns.
     */
    RexxObjectPtr SupplierIndex(RexxSupplierObject a1) { return threadContext->SupplierIndex(a1); }
    /**
     * Answers 1 (true) where the supplier is at an entry, and 0 (false) where it has moved
     * past its last one.
     */
    logical_t SupplierAvailable(RexxSupplierObject a1) { return threadContext->SupplierAvailable(a1); }
    /**
     * Moves the supplier to its next entry. Past the last entry it holds error 93.937, which
     * the caller gets when the call returns.
     */
    void SupplierNext(RexxSupplierObject a1) { threadContext->SupplierNext(a1); }
    /**
     * Makes a supplier whose entries are the places of the first array, each with the item
     * of the second array at the same place as its index.
     */
    RexxSupplierObject NewSupplier(RexxArrayObject a1, RexxArrayObject a2) { return threadContext->NewSupplier(a1, a2); }
    /**
     * Makes a new, empty stem with the name given, or with the null string as its name where
     * the name is `NULL`.
     */
    RexxStemObject NewStem(CSTRING a1) { return threadContext->NewStem(a1); }
    /**
     * Stores the object in the stem under the tail, which is used as written and not
     * upper-cased. A null tail is the null string. See r[native.threads.members].
     */
    void SetStemElement(RexxStemObject a1, CSTRING a2, RexxObjectPtr a3) { threadContext->SetStemElement(a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail, used as written, or `NULLOBJECT` where
     * it holds none there, even where the stem has a default. A null tail is the null string.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemElement(RexxStemObject a1, CSTRING a2) { return threadContext->GetStemElement(a1, a2); }
    /**
     * Removes the object the stem holds under the tail, used as written. A null tail is the
     * null string. See r[native.threads.members].
     */
    void DropStemElement(RexxStemObject a1, CSTRING a2) { threadContext->DropStemElement(a1, a2); }
    /**
     * Stores the object in the stem under the tail that the index spells as a decimal whole
     * number. See r[native.threads.members].
     */
    void SetStemArrayElement(RexxStemObject a1, size_t a2, RexxObjectPtr a3) { threadContext->SetStemArrayElement(a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail that the index spells as a decimal
     * whole number, or `NULLOBJECT` where it holds none there.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemArrayElement(RexxStemObject a1, size_t a2) { return threadContext->GetStemArrayElement(a1, a2); }
    /**
     * Removes the object the stem holds under the tail that the index spells as a decimal
     * whole number. See r[native.threads.members].
     */
    void DropStemArrayElement(RexxStemObject a1, size_t a2) { threadContext->DropStemArrayElement(a1, a2); }
    /**
     * Answers a new `Directory` with an entry for each tail of the stem that holds an
     * object, the tail as its index. The default is not in it.
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetAllStemElements(RexxStemObject a1) { return threadContext->GetAllStemElements(a1); }
    /**
     * Answers the stem's default value, or the stem's name where it has no default.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemValue(RexxStemObject a1) { return threadContext->GetStemValue(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Stem` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsStem(RexxObjectPtr a1) { return threadContext->IsStem(a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, in the caller once the call returns, replacing any condition the call
     * holds. The call's result is not delivered. A number that names no error raises 98.941
     * instead. See r[native.calls.raise].
     */
    void RaiseException0(size_t a1) { threadContext->RaiseException0(a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException1(size_t a1, RexxObjectPtr a2) { threadContext->RaiseException1(a1, a2); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException2(size_t a1, RexxObjectPtr a2, RexxObjectPtr a3) { threadContext->RaiseException2(a1, a2, a3); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the items of the
     * array as its substitutions, in the caller once the call returns, replacing any condition
     * the call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException(size_t a1, RexxArrayObject a2) { threadContext->RaiseException(a1, a2); }
    /**
     * Raises the condition the name gives, in any case, with the description, additional
     * object and result, at the calling clause once the call has delivered its result. A
     * `SYNTAX` name raises error 93.984 instead (r[native.calls.condition.syntax]), and a
     * description, additional object or result handle the call does not hold raises 93.911.
     * See r[native.calls.condition].
     */
    void RaiseCondition(CSTRING a1, RexxStringObject a2, RexxObjectPtr a3, RexxObjectPtr a4) { threadContext->RaiseCondition(a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the call holds a condition, such as one a message it sent
     * raised, and 0 (false) otherwise. See r[native.calls.send].
     */
    logical_t CheckCondition() { return threadContext->CheckCondition(); }
    /**
     * Answers the condition object, a `Directory`, of the condition the call holds, or
     * `NULLOBJECT` where it holds none. See r[native.calls.send].
     */
    RexxDirectoryObject GetConditionInfo() { return threadContext->GetConditionInfo(); }
    /**
     * Fills the `RexxCondition` record from the condition object's entries, giving the
     * description only where `IsString` counts it a string and the additional object only
     * where it is exactly an `Array`. Its `code` is the error's major number times 1000 plus
     * its minor number, and for `SYNTAX` its `rc` is the major number. See
     * r[native.calls.deviation.173].
     */
    void DecodeConditionInfo(RexxDirectoryObject a1, RexxCondition *a2) { threadContext->DecodeConditionInfo(a1, a2); }
    /**
     * Discards the condition the call holds, so that it is not raised in the caller when the
     * call returns. See r[native.calls.send.cleared].
     */
    void ClearCondition() { threadContext->ClearCondition(); }
    /**
     * Writes the error report of the `SYNTAX` condition the call holds to the trace output
     * and answers the error's major number. Answers 0 where the call holds no condition or
     * one other than `SYNTAX`.
     */
    logical_t DisplayCondition() { return threadContext->DisplayCondition(); }
    /**
     * Answers the address of the `MutableBuffer`'s bytes, writable up to its capacity, or
     * `NULL` where the object is no `MutableBuffer`.
     */
    POINTER MutableBufferData(RexxMutableBufferObject a1) { return threadContext->MutableBufferData(a1); }
    /**
     * Answers the length of the `MutableBuffer`'s data, or 0 where the object is no
     * `MutableBuffer`.
     */
    size_t MutableBufferLength(RexxMutableBufferObject a1) { return threadContext->MutableBufferLength(a1); }
    /**
     * Sets the length of the `MutableBuffer`'s data, capped at its capacity, and answers the
     * length set, or 0 where the object is no `MutableBuffer`. Where the length grows, the new
     * bytes are set to NUL, including any that were written through `MutableBufferData` first.
     */
    size_t SetMutableBufferLength(RexxMutableBufferObject a1, size_t a2) { return threadContext->SetMutableBufferLength(a1, a2); }
    /**
     * Makes an empty `MutableBuffer` whose capacity is the size given and answers it. Where
     * that room cannot be reserved it answers a buffer of capacity 0, with no condition, so
     * check `MutableBufferCapacity` before writing.
     */
    RexxMutableBufferObject NewMutableBuffer(wholenumber_t a1) { return threadContext->NewMutableBuffer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `MutableBuffer` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsMutableBuffer(RexxObjectPtr a1) { return threadContext->IsMutableBuffer(a1); }
    /**
     * Answers the capacity of the `MutableBuffer`, the bytes it can hold without growing, or
     * 0 where the object is no `MutableBuffer`.
     */
    size_t MutableBufferCapacity(RexxMutableBufferObject a1) { return threadContext->MutableBufferCapacity(a1); }
    /**
     * Grows the `MutableBuffer`'s capacity to hold at least the size given, leaving it as it
     * is where it is already that large, and answers the address of its bytes afterwards, or
     * `NULL` where the object is no `MutableBuffer`. Where the room cannot be reserved the
     * capacity stays as it was and the address is still answered, so check
     * `MutableBufferCapacity` before writing.
     */
    POINTER SetMutableBufferCapacity(RexxMutableBufferObject a1, size_t a2) { return threadContext->SetMutableBufferCapacity(a1, a2); }
    /**
     * Answers the name of the variable the `VariableReference` stands for.
     */
    RexxStringObject VariableReferenceName(RexxVariableReferenceObject a1) { return threadContext->VariableReferenceName(a1); }
    /**
     * Answers the value of the variable the `VariableReference` stands for.
     */
    RexxObjectPtr VariableReferenceValue(RexxVariableReferenceObject a1) { return threadContext->VariableReferenceValue(a1); }
    /**
     * Assigns the object to the variable the `VariableReference` stands for.
     */
    void SetVariableReferenceValue(RexxVariableReferenceObject a1, RexxObjectPtr a2) { threadContext->SetVariableReferenceValue(a1, a2); }
    /**
     * Answers 1 (true) where the object is an instance of `VariableReference` itself, not of
     * a subclass, and 0 (false) otherwise.
     */
    logical_t IsVariableReference(RexxObjectPtr a1) { return threadContext->IsVariableReference(a1); }
    /**
     * Stores the object in the `StringTable` under the index the string gives, replacing any
     * item there. A null name is the null string. See r[native.threads.members].
     */
    void StringTablePut(RexxStringTableObject a1, RexxObjectPtr a2, CSTRING a3) { threadContext->StringTablePut(a1, a2, a3); }
    /**
     * Answers the item the `StringTable` holds under the index the string gives, or
     * `NULLOBJECT` where it holds none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableAt(RexxStringTableObject a1, CSTRING a2) { return threadContext->StringTableAt(a1, a2); }
    /**
     * Removes the entry under the index the string gives from the `StringTable` and answers
     * its item, or `NULLOBJECT` where there is none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableRemove(RexxStringTableObject a1, CSTRING a2) { return threadContext->StringTableRemove(a1, a2); }
    /**
     * Makes an empty `StringTable` and answers it.
     */
    RexxStringTableObject NewStringTable() { return threadContext->NewStringTable(); }
    /**
     * Answers 1 (true) where the object is an instance of `StringTable` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsStringTable(RexxObjectPtr a1) { return threadContext->IsStringTable(a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, starting the method search at the scope
     * class as `~name:scope` does, and answers its result, or `NULLOBJECT` where there is none
     * or a condition was raised or thrown. A null name, or an argument array that is null or
     * not an `Array`, sends nothing and answers `NULLOBJECT`. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessageScoped(RexxObjectPtr a1, CSTRING a2, RexxClassObject a3, RexxArrayObject a4) { return threadContext->SendMessageScoped(a1, a2, a3, a4); }
    /**
     * Answers the interpreter instance the thread context belongs to, the same for every
     * activity of that interpreter. See r[native.threads.instance].
     */
    RexxInstance *GetInterpreterInstance() { return threadContext->GetInterpreterInstance(); }
    /**
     * Raises the condition the condition object, a `Directory`, describes, at the calling
     * clause once the call returns, keeping the object's other entries in the condition object
     * it gets. A null handle or one the call does not hold raises 93.911, an object that is
     * not exactly a `Directory` raises 93.948, and one that describes no condition raises
     * 93.983. See r[native.calls.condition-object] and
     * r[native.calls.condition-object.checks].
     */
    void RaiseConditionObject(RexxDirectoryObject a1) { threadContext->RaiseConditionObject(a1); }
    /**
     * Throws the condition the condition object, a `Directory`, describes, as `Throw` does,
     * but returns: the routine goes on and the condition is thrown when it returns. An object
     * that fails the checks of `RaiseConditionObject` raises that error, not thrown. Available
     * from `THREAD_INTERFACE_VERSION_5_3_0`. See r[native.calls.throw-object].
     */
    void ThrowObject(RexxDirectoryObject a1) { threadContext->ThrowObject(a1); }
    /**
     * Answers the address the object's `CSELF` variable holds, a `Pointer`'s value or a
     * `Buffer`'s data, looking in the variables of the scope class and then of the scopes
     * after it in the object's class order, mixins included, and stopping at the first that
     * has a `CSELF` variable. Answers `NULL` where none has one, or the one found holds
     * neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->ObjectToCSelf(a1, a2); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumber(wholenumber_t a1) { return threadContext->WholeNumber(a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr Uintptr(uintptr_t a1) { return threadContext->Uintptr(a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr Intptr(intptr_t a1) { return threadContext->Intptr(a1); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSize(size_t a1) { return threadContext->StringSize(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t WholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return threadContext->WholeNumber(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t StringSize(RexxObjectPtr a1, size_t *a2) { return threadContext->StringSize(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64(int64_t a1) { return threadContext->Int64(a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64(uint64_t a1) { return threadContext->UnsignedInt64(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int64(RexxObjectPtr a1, int64_t *a2) { return threadContext->Int64(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return threadContext->UnsignedInt64(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32(int32_t a1) { return threadContext->Int32(a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32(uint32_t a1) { return threadContext->UnsignedInt32(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int32(RexxObjectPtr a1, int32_t *a2) { return threadContext->Int32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return threadContext->UnsignedInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Uintptr(RexxObjectPtr a1, uintptr_t *a2) { return threadContext->Uintptr(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Intptr(RexxObjectPtr a1, intptr_t *a2) { return threadContext->Intptr(a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t Logical(RexxObjectPtr a1, logical_t *a2) { return threadContext->Logical(a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr Logical(logical_t a1) { return threadContext->Logical(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr Double(double a1) { return threadContext->Double(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Double(RexxObjectPtr a1, double *a2) { return threadContext->Double(a1, a2); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING CString(RexxObjectPtr a1) { return threadContext->CString(a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject String(CSTRING a1, size_t a2) { return threadContext->String(a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject String(CSTRING a1) { return threadContext->String(a1); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject CString(CSTRING a1) { return threadContext->CString(a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject Array(RexxObjectPtr a1) { return threadContext->Array(a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->Array(a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return threadContext->Array(a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->Array(a1, a2, a3, a4); }
    /**
     * The `.nil` object.
     */
    RexxObjectPtr Nil() { return threadContext->Nil(); }
    /**
     * The `.true` object, the string `1`.
     */
    RexxObjectPtr True() { return threadContext->True(); }
    /**
     * The `.false` object, the string `0`.
     */
    RexxObjectPtr False() { return threadContext->False(); }
    /**
     * The null string, the string of length 0.
     */
    RexxStringObject NullString() { return threadContext->NullString(); }
    /**
     * Answers the version of the interpreter, `REXX_CURRENT_INTERPRETER_VERSION`, in the
     * form `0x00xxyyzz`. See r[native.header.versions].
     */
    size_t InterpreterVersion() { return threadContext->InterpreterVersion(); }
    /**
     * Answers the language level the interpreter implements, `REXX_CURRENT_LANGUAGE_LEVEL`,
     * in the form `0x0000mmnn`. See r[native.header.versions].
     */
    size_t LanguageLevel() { return threadContext->LanguageLevel(); }
    /**
     * Makes the handler, of type `DIRECT_COMMAND_ENVIRONMENT` or
     * `REDIRECTING_COMMAND_ENVIRONMENT`, run the commands sent to the environment name, in any
     * case, in place of the one it had. Any other type, a null name or a null handler
     * registers nothing. See r[native.handlers.add].
     */
    void AddCommandEnvironment(const char *a1, REXXPFN a2, int a3) { threadContext->AddCommandEnvironment(a1, a2, a3); }
    /**
     * Adds the handler as `AddCommandEnvironment` does, but over the one in use under the
     * name, which `.CommandHandler~deregister` uncovers again. Answers `true` where it was
     * added, and `false` otherwise. See r[native.handlers.add].
     */
    logical_t StackCommandEnvironment(const char *a1, REXXPFN a2, int a3) { return threadContext->StackCommandEnvironment(a1, a2, a3); }
    /**
     * The pointer the `APPLICATION_DATA` option of `RexxCreateInterpreter`
     * gave the instance, or null where it gave none.
     */
    POINTER GetApplicationData() { return threadContext->GetApplicationData(); }
#endif
};

/**
 * `RexxCallContext_`.
 */
struct RexxCallContext_ {
    /**
     * The thread context of the thread the call runs on, set by the interpreter. The
     * context's thread context methods call through it.
     */
    RexxThreadContext *threadContext;
    /**
     * The call context's interface table, set by the interpreter. Most C++ methods of the
     * context call a member of this table, not always the one of the same name. See
     * r[native.header.context-methods].
     */
    CallContextInterface *functions;
    /**
     * The descriptor array of the running call, the result in element 0 and then one
     * per declared parameter, set by the interpreter while the entry runs and NULL
     * otherwise. `argumentExists` reads it.
     */
    ValueDescriptor *arguments;
#ifdef __cplusplus
    /**
     * Answers the routine's arguments as an `Array`, an omitted argument an empty slot.
     * Every call answers the same array. See r[native.calls.arglist].
     */
    RexxArrayObject GetArguments() { return functions->GetArguments(this); }
    /**
     * Answers the routine's argument at the index, counting from 1, or `NULLOBJECT` where
     * that argument was omitted or the index is 0 or past the last argument.
     */
    RexxObjectPtr GetArgument(size_t a1) { return functions->GetArgument(this, a1); }
    /**
     * Answers the name the routine was called by, as the call wrote it, as a `CSTRING` that
     * stays valid at least until the routine returns. See r[native.calls.name].
     */
    CSTRING GetRoutineName() { return functions->GetRoutineName(this); }
    /**
     * Answers the `Routine` object that is running.
     */
    RexxRoutineObject GetRoutine() { return functions->GetRoutine(this); }
    /**
     * Assigns the value to the caller's variable the name gives, in any case, a stem or
     * compound name included. A `NULLOBJECT` value assigns nothing. In a routine that no Rexx
     * code called, such as one `CallRoutine` runs, it does nothing. See
     * r[native.calls.variables].
     */
    void SetContextVariable(CSTRING a1, RexxObjectPtr a2) { functions->SetContextVariable(this, a1, a2); }
    /**
     * Answers the value of the caller's variable the name gives, in any case, a compound name
     * included, or `NULLOBJECT` where it has none. A symbol that starts with a digit, a
     * number, one whose `E` lacks digits, such as `.5E`, and a single period answer themselves
     * as a String. An environment symbol such as `.nil`, and a name that is no symbol, answer
     * `NULLOBJECT`. In a routine that no Rexx code called, such as one `CallRoutine` runs, it
     * answers `NULLOBJECT`. See r[native.calls.variables] and
     * r[native.calls.variables.symbols].
     */
    RexxObjectPtr GetContextVariable(CSTRING a1) { return functions->GetContextVariable(this, a1); }
    /**
     * Drops the caller's variable the name gives, in any case, a stem or compound name
     * included. In a routine that no Rexx code called, such as one `CallRoutine` runs, it does
     * nothing. See r[native.calls.variables].
     */
    void DropContextVariable(CSTRING a1) { functions->DropContextVariable(this, a1); }
    /**
     * Answers a `Directory` of the caller's variables and their values. In a routine that no
     * Rexx code called, such as one `CallRoutine` runs, the Directory is empty.
     */
    RexxDirectoryObject GetAllContextVariables() { return functions->GetAllContextVariables(this); }
    /**
     * Answers the object where it is a `Stem`, and otherwise the caller's stem variable that
     * the object's string value names, in any case, with or without its final period.
     * Answers `NULLOBJECT` where that value is no stem name.
     */
    RexxStemObject ResolveStemVariable(RexxObjectPtr a1) { return functions->ResolveStemVariable(this, a1); }
    /**
     * Raises `SYNTAX` error 40.1 naming the routine, which the caller gets once the routine
     * returns. The routine goes on running. See r[native.calls.raise].
     */
    void InvalidRoutine() { functions->InvalidRoutine(this); }
    /**
     * Answers the caller's `NUMERIC DIGITS` setting. See r[native.calls.numeric].
     */
    stringsize_t GetContextDigits() { return functions->GetContextDigits(this); }
    /**
     * Answers the caller's `NUMERIC FUZZ` setting. See r[native.calls.numeric].
     */
    stringsize_t GetContextFuzz() { return functions->GetContextFuzz(this); }
    /**
     * Answers 1 (true) where the caller's `NUMERIC FORM` is `ENGINEERING` and 0 (false)
     * where it is `SCIENTIFIC`. See r[native.calls.numeric].
     */
    logical_t GetContextForm() { return functions->GetContextForm(this); }
    /**
     * Answers the caller's `RexxContext` object, the one `.context` gives in the calling
     * Rexx code.
     */
    RexxObjectPtr GetCallerContext() { return functions->GetCallerContext(this); }
    /**
     * Answers the class that a period followed by the name, in any case, gives in the
     * calling Rexx code, or `NULLOBJECT` where that is no class.
     */
    RexxClassObject FindContextClass(CSTRING a1) { return functions->FindContextClass(this, a1); }
    /**
     * Answers a `VariableReference` to the caller's variable the name gives, in any case, or
     * `NULLOBJECT` where the name is no simple or stem variable name. In a routine that no
     * Rexx code called, such as one `CallRoutine` runs, it answers `NULLOBJECT`.
     */
    RexxVariableReferenceObject GetContextVariableReference(CSTRING a1) { return functions->GetContextVariableReference(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, as `RaiseException0` does, but the call does not return: the routine's
     * code after it does not run. Only the thread that runs the call may call it: from another
     * thread it does nothing and returns, and the call raises 98.983 once it returns. See
     * r[native.threads.context.deviation.19].
     */
    void ThrowException0(size_t a1) { functions->ThrowException0(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, as `RaiseException1` does, but the call does not return: the
     * routine's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void ThrowException1(size_t a1, RexxObjectPtr a2) { functions->ThrowException1(this, a1, a2); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, as `RaiseException2` does, but the call does not return: the
     * routine's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void ThrowException2(size_t a1, RexxObjectPtr a2, RexxObjectPtr a3) { functions->ThrowException2(this, a1, a2, a3); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
     * items as its substitutions, as `RaiseException` does, but the call does not return: the
     * routine's code after it does not run. Only the thread that runs the call may call it:
     * from another thread it does nothing and returns, and the call raises 98.983 once it
     * returns. See r[native.threads.context.deviation.19].
     */
    void ThrowException(size_t a1, RexxArrayObject a2) { functions->ThrowException(this, a1, a2); }
    /**
     * Raises the condition the name gives, with the description, additional object and result
     * where given, as `RaiseCondition` does, but the call does not return. The result, where
     * given, is what the routine answers; where none is given, a function call raises error
     * 44.1. A `SYNTAX` name raises error 93.984 instead. See r[native.calls.condition.syntax].
     * Only the thread that runs the call may call it: from another thread it does nothing and
     * returns, and the call raises 98.983 once it returns. See
     * r[native.threads.context.deviation.19].
     */
    void ThrowCondition(CSTRING a1, RexxStringObject a2, RexxObjectPtr a3, RexxObjectPtr a4) { functions->ThrowCondition(this, a1, a2, a3, a4); }
    /**
     * Throws the condition the name gives, with the RC, description and additional object
     * where given, at the clause that called the routine, and does not return. Available from
     * `CALL_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
     * r[native.calls.throw] and r[native.calls.throw.arguments]. Only the thread that runs the
     * call may call it: from another thread it does nothing and returns, and the call raises
     * 98.983 once it returns. See r[native.threads.context.deviation.19].
     */
    void Throw(CSTRING a1, RexxObjectPtr a2, RexxStringObject a3, RexxObjectPtr a4) { functions->Throw(this, a1, a2, a3, a4); }
    /**
     * Holds the object until `ReleaseGlobalReference` releases it, so that its handle stays
     * valid in later native calls, and answers that handle, or `NULLOBJECT` where the handle
     * names no object. Each request adds a hold: an object requested twice answers the same
     * handle and stays held until it has been released twice.
     */
    RexxObjectPtr RequestGlobalReference(RexxObjectPtr a1) { return threadContext->RequestGlobalReference(a1); }
    /**
     * Releases one hold that `RequestGlobalReference` took; once each request has been
     * released, the object can be collected when nothing else holds it. The handle still
     * names the object until it is collected. A handle that names no global reference is
     * ignored.
     */
    void ReleaseGlobalReference(RexxObjectPtr a1) { threadContext->ReleaseGlobalReference(a1); }
    /**
     * Drops the local reference that keeps the object alive, so that it can be collected once
     * nothing else holds it. The handle still names the object until it is collected. On an
     * attached thread's context it also drops the copies made for the object, so an address
     * that `StringData`, `ObjectToStringValue` or `BufferStringData` answered for it is no
     * longer valid.
     */
    void ReleaseLocalReference(RexxObjectPtr a1) { threadContext->ReleaseLocalReference(a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, and answers its result, or `NULLOBJECT`
     * where there is none or a condition was raised or thrown. A null array, or an object that
     * is not an `Array`, sends nothing and answers `NULLOBJECT` with no condition. See
     * r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage(RexxObjectPtr a1, CSTRING a2, RexxArrayObject a3) { return threadContext->SendMessage(a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with no arguments and
     * answers its result, or `NULLOBJECT` where there is none or a condition was raised or
     * thrown. See r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage0(RexxObjectPtr a1, CSTRING a2) { return threadContext->SendMessage0(a1, a2); }
    /**
     * Sends the message named by the string, in any case, to the object with one argument,
     * omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where there is
     * none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage1(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3) { return threadContext->SendMessage1(a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with two arguments,
     * each omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage2(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->SendMessage2(a1, a2, a3, a4); }
    /**
     * Answers the directory that `.local` names.
     */
    RexxDirectoryObject GetLocalEnvironment() { return threadContext->GetLocalEnvironment(); }
    /**
     * Answers the directory that `.environment` names.
     */
    RexxDirectoryObject GetGlobalEnvironment() { return threadContext->GetGlobalEnvironment(); }
    /**
     * Answers whether the object is an instance of the class, as the built-in `isInstanceOf`
     * method decides (an override does not run), and `false` where the handle names no object.
     * A handle that is not a class answers `false` and holds error 88.914, which the caller
     * gets when the call returns. See r[native.threads.members].
     */
    logical_t IsInstanceOf(RexxObjectPtr a1, RexxClassObject a2) { return threadContext->IsInstanceOf(a1, a2); }
    /**
     * Answers whether the object is an instance of the class that the name names, found as
     * `FindClass` finds it, and `false` where the name names no class.
     * See r[native.threads.members].
     */
    logical_t IsOfType(RexxObjectPtr a1, CSTRING a2) { return threadContext->IsOfType(a1, a2); }
    /**
     * Answers whether the object has a method for the name, in any case, as the built-in
     * `hasMethod` method decides (an override does not run). See r[native.threads.members].
     */
    logical_t HasMethod(RexxObjectPtr a1, CSTRING a2) { return threadContext->HasMethod(a1, a2); }
    /**
     * Loads the package that the name resolves to by the program search, runs its prologue
     * and answers it, or `NULLOBJECT` where loading raised a condition. A package already
     * loaded under the name is answered again without loading it anew.
     */
    RexxPackageObject LoadPackage(CSTRING a1) { return threadContext->LoadPackage(a1); }
    /**
     * Loads a package from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition. A package
     * already loaded under the name is answered as it is.
     */
    RexxPackageObject LoadPackageFromData(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->LoadPackageFromData(a1, a2, a3); }
    /**
     * Loads the native library of the given name, as a package's `loadLibrary` method does,
     * and answers `true` where it is loaded, or `false` where it is not found or its version
     * check or loader raised a condition. A library already loaded is not loaded again. Where
     * the loader leaves by a `Throw` member, this call does not return either, and the calling
     * extension is left too.
     */
    logical_t LoadLibrary(CSTRING a1) { return threadContext->LoadLibrary(a1); }
    /**
     * Registers the package entry as the native library of the given name, running its loader,
     * and answers `true`. Answers `false` where a library of that name is held already, the
     * entry is null, or its version check or loader raised a condition. Where the loader
     * leaves by a `Throw` member, this call does not return either, and the calling extension
     * is left too.
     */
    logical_t RegisterLibrary(CSTRING a1, RexxPackageEntry *a2) { return threadContext->RegisterLibrary(a1, a2); }
    /**
     * Answers the class that the name, in any case, names in the context of the running
     * native call, or `NULLOBJECT` where it names no class.
     */
    RexxClassObject FindClass(CSTRING a1) { return threadContext->FindClass(a1); }
    /**
     * Answers the class that the name, in any case, names in the package, as the built-in
     * `findClass` method of a package finds it, or `NULLOBJECT` where it finds no class. An
     * object that is not a `Package` answers `NULLOBJECT` and holds error 97.1. See
     * r[native.threads.members].
     */
    RexxClassObject FindPackageClass(RexxPackageObject a1, CSTRING a2) { return threadContext->FindPackageClass(a1, a2); }
    /**
     * Answers a table of the routines that the package holds, public or not, by name, as the
     * built-in `routines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageRoutines(RexxPackageObject a1) { return threadContext->GetPackageRoutines(a1); }
    /**
     * Answers a table of the public routines of the package, by name, as the built-in
     * `publicRoutines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicRoutines(RexxPackageObject a1) { return threadContext->GetPackagePublicRoutines(a1); }
    /**
     * Answers a table of the classes that the package holds, public or not, by name, as the
     * built-in `classes` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageClasses(RexxPackageObject a1) { return threadContext->GetPackageClasses(a1); }
    /**
     * Answers a table of the public classes of the package, by name, as the built-in
     * `publicClasses` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicClasses(RexxPackageObject a1) { return threadContext->GetPackagePublicClasses(a1); }
    /**
     * Answers a table of the methods that the package defines outside any class, by name, as
     * the built-in `definedMethods` method of a package answers it (an override does not run).
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetPackageMethods(RexxPackageObject a1) { return threadContext->GetPackageMethods(a1); }
    /**
     * Runs the routine with the items of the array as its arguments, or with none for a null
     * array, and answers its result, or `NULLOBJECT` where there is none or a condition was
     * raised or thrown. See r[native.calls.send.thrown].
     */
    RexxObjectPtr CallRoutine(RexxRoutineObject a1, RexxArrayObject a2) { return threadContext->CallRoutine(a1, a2); }
    /**
     * Runs the program file that the name resolves to, with the items of the array as its
     * arguments, or with none for a null array, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised, such as error 3.901 where no program is found.
     * An argument array that is not an `Array` runs nothing.
     */
    RexxObjectPtr CallProgram(CSTRING a1, RexxArrayObject a2) { return threadContext->CallProgram(a1, a2); }
    /**
     * Makes a `Method` from the source text of the given length under the given name and
     * answers it, or `NULLOBJECT` where compiling it raised a condition.
     */
    RexxMethodObject NewMethod(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->NewMethod(a1, a2, a3); }
    /**
     * Makes a `Routine` from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition.
     */
    RexxRoutineObject NewRoutine(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->NewRoutine(a1, a2, a3); }
    /**
     * Answers whether the object is a `Routine`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsRoutine(RexxObjectPtr a1) { return threadContext->IsRoutine(a1); }
    /**
     * Answers whether the object is a `Method`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsMethod(RexxObjectPtr a1) { return threadContext->IsMethod(a1); }
    /**
     * Answers the package of the routine, as the routine's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetRoutinePackage(RexxRoutineObject a1) { return threadContext->GetRoutinePackage(a1); }
    /**
     * Answers the package of the method, as the method's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetMethodPackage(RexxMethodObject a1) { return threadContext->GetMethodPackage(a1); }
    /**
     * Answers the address that a `Pointer` or a `Buffer` in the object's `CSELF` variable
     * holds, or `NULL` where the object has no `CSELF` variable or it holds neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1) { return threadContext->ObjectToCSelf(a1); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumberToObject(wholenumber_t a1) { return threadContext->WholeNumberToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr UintptrToObject(uintptr_t a1) { return threadContext->UintptrToObject(a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr IntptrToObject(intptr_t a1) { return threadContext->IntptrToObject(a1); }
    /**
     * Converts the descriptor's value, read as its type, to an object as a routine's result
     * of that type is converted. Answers `NULLOBJECT` where the descriptor is null, its type
     * is special, optional or unknown, or it holds a null object or `CSTRING`.
     */
    RexxObjectPtr ValueToObject(ValueDescriptor *a1) { return threadContext->ValueToObject(a1); }
    /**
     * Answers an Array of the given number of items, each the object `ValueToObject` makes of
     * the descriptor at that position, with an empty slot where it makes none. A null
     * descriptor pointer with a count other than 0 answers `NULLOBJECT`.
     */
    RexxArrayObject ValuesToObject(ValueDescriptor *a1, size_t a2) { return threadContext->ValuesToObject(a1, a2); }
    /**
     * Converts the object as an argument of the descriptor's type is converted and stores it
     * in the descriptor's value, leaving type and flags. Answers 0 (false), clearing any
     * condition, where it does not convert or the type is special, optional or unknown.
     */
    logical_t ObjectToValue(RexxObjectPtr a1, ValueDescriptor *a2) { return threadContext->ObjectToValue(a1, a2); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSizeToObject(size_t a1) { return threadContext->StringSizeToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToWholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return threadContext->ObjectToWholeNumber(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToStringSize(RexxObjectPtr a1, size_t *a2) { return threadContext->ObjectToStringSize(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64ToObject(int64_t a1) { return threadContext->Int64ToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64ToObject(uint64_t a1) { return threadContext->UnsignedInt64ToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt64(RexxObjectPtr a1, int64_t *a2) { return threadContext->ObjectToInt64(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return threadContext->ObjectToUnsignedInt64(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32ToObject(int32_t a1) { return threadContext->Int32ToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32ToObject(uint32_t a1) { return threadContext->UnsignedInt32ToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt32(RexxObjectPtr a1, int32_t *a2) { return threadContext->ObjectToInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return threadContext->ObjectToUnsignedInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUintptr(RexxObjectPtr a1, uintptr_t *a2) { return threadContext->ObjectToUintptr(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToIntptr(RexxObjectPtr a1, intptr_t *a2) { return threadContext->ObjectToIntptr(a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToLogical(RexxObjectPtr a1, logical_t *a2) { return threadContext->ObjectToLogical(a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr LogicalToObject(logical_t a1) { return threadContext->LogicalToObject(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr DoubleToObject(double a1) { return threadContext->DoubleToObject(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to the given number of significant digits
     * and answers it; a value that is not a number becomes `nan`, `+infinity` or
     * `-infinity`.
     */
    RexxObjectPtr DoubleToObjectWithPrecision(double a1, size_t a2) { return threadContext->DoubleToObjectWithPrecision(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToDouble(RexxObjectPtr a1, double *a2) { return threadContext->ObjectToDouble(a1, a2); }
    /**
     * Answers the object's string value as a String, the object itself where it is one, or
     * `NULLOBJECT` where getting the string value raises a condition.
     */
    RexxStringObject ObjectToString(RexxObjectPtr a1) { return threadContext->ObjectToString(a1); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING ObjectToStringValue(RexxObjectPtr a1) { return threadContext->ObjectToStringValue(a1); }
    /**
     * Copies the string's bytes from the one-based offset into the buffer, at most the
     * buffer's length, and answers how many it copied: 0 where the offset is 0 or past the
     * end, the buffer is null or the object is not a string.
     */
    size_t StringGet(RexxStringObject a1, size_t a2, POINTER a3, size_t a4) { return threadContext->StringGet(a1, a2, a3, a4); }
    /**
     * Answers the number of bytes in the string, or 0 where the object is not a string.
     */
    size_t StringLength(RexxStringObject a1) { return threadContext->StringLength(a1); }
    /**
     * Answers the address of the string's bytes followed by a NUL, the same address each time
     * for the same string, or `NULL` where the object is not a string. The address stays valid
     * until the call ends, or on an attached thread until it detaches or releases the object's
     * local reference.
     */
    CSTRING StringData(RexxStringObject a1) { return threadContext->StringData(a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject NewString(CSTRING a1, size_t a2) { return threadContext->NewString(a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject NewStringFromAsciiz(CSTRING a1) { return threadContext->NewStringFromAsciiz(a1); }
    /**
     * Answers the string with its ASCII letters in uppercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringUpper(RexxStringObject a1) { return threadContext->StringUpper(a1); }
    /**
     * Answers the string with its ASCII letters in lowercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringLower(RexxStringObject a1) { return threadContext->StringLower(a1); }
    /**
     * Answers 1 (true) where the object is an instance of String itself, and 0 (false) for
     * any other object, an instance of a subclass of String included. See
     * r[native.calls.isstring].
     */
    logical_t IsString(RexxObjectPtr a1) { return threadContext->IsString(a1); }
    /**
     * Makes a String of the given length, its bytes zeros, whose value the extension writes
     * through `BufferStringData` and then sets with `FinishBufferString`.
     */
    RexxBufferStringObject NewBufferString(size_t a1) { return threadContext->NewBufferString(a1); }
    /**
     * Answers the length the buffer string was made with, or the length a `FinishBufferString`
     * gave it once one has; the byte length of any other string; or 0 where the object is not
     * a string.
     */
    size_t BufferStringLength(RexxBufferStringObject a1) { return threadContext->BufferStringLength(a1); }
    /**
     * Answers the address through which the extension writes the buffer string's bytes, or
     * `NULL` where the object is not a string that `NewBufferString` made. The address stays
     * valid until the call ends, or on an attached thread until it detaches or releases the
     * object's local reference.
     */
    POINTER BufferStringData(RexxBufferStringObject a1) { return threadContext->BufferStringData(a1); }
    /**
     * Makes the first given number of bytes written through `BufferStringData`, at most the
     * string's length, its value, and answers the same string. A later call can only shorten
     * it. A string that `NewBufferString` did not make is answered unchanged.
     */
    RexxStringObject FinishBufferString(RexxBufferStringObject a1, size_t a2) { return threadContext->FinishBufferString(a1, a2); }
    /**
     * Stores the object in the directory under the name, replacing any entry it had there. A
     * null name is the null string. See r[native.threads.members].
     */
    void DirectoryPut(RexxDirectoryObject a1, RexxObjectPtr a2, CSTRING a3) { threadContext->DirectoryPut(a1, a2, a3); }
    /**
     * Answers the object the directory holds under the name, or `NULLOBJECT` where it has no
     * entry there. A null name is the null string. See r[native.threads.members].
     */
    RexxObjectPtr DirectoryAt(RexxDirectoryObject a1, CSTRING a2) { return threadContext->DirectoryAt(a1, a2); }
    /**
     * Removes the entry under the name from the directory and answers the object it held, or
     * `NULLOBJECT` where it had none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr DirectoryRemove(RexxDirectoryObject a1, CSTRING a2) { return threadContext->DirectoryRemove(a1, a2); }
    /**
     * Makes a new, empty `Directory`.
     */
    RexxDirectoryObject NewDirectory() { return threadContext->NewDirectory(); }
    /**
     * Answers 1 (true) where the object is an instance of `Directory` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsDirectory(RexxObjectPtr a1) { return threadContext->IsDirectory(a1); }
    /**
     * Answers the item at the index of the array, counting from 1, or `NULLOBJECT` where it
     * holds none there. An index of 0 answers `NULLOBJECT` and holds error 93.907, which the
     * caller gets when the call returns. See r[native.threads.members].
     */
    RexxObjectPtr ArrayAt(RexxArrayObject a1, size_t a2) { return threadContext->ArrayAt(a1, a2); }
    /**
     * Stores the object in the array at the index, counting from 1. An index of 0 stores
     * nothing and holds error 93.907, which the caller gets when the call returns. See
     * r[native.threads.members].
     */
    void ArrayPut(RexxArrayObject a1, RexxObjectPtr a2, size_t a3) { threadContext->ArrayPut(a1, a2, a3); }
    /**
     * Puts the object at the index after the highest one that holds an item and answers that
     * index, or 0 where the append fails. See r[native.threads.members].
     */
    size_t ArrayAppend(RexxArrayObject a1, RexxObjectPtr a2) { return threadContext->ArrayAppend(a1, a2); }
    /**
     * Appends a string made of the given number of bytes at the address, as `ArrayAppend`
     * does, and answers its index. A `NULL` address with a nonzero length appends nothing
     * and answers 0. See r[native.threads.members].
     */
    size_t ArrayAppendString(RexxArrayObject a1, CSTRING a2, size_t a3) { return threadContext->ArrayAppendString(a1, a2, a3); }
    /**
     * Answers the number of places the array has, empty ones included. For an object that is
     * not an array it answers 0 and holds error 97.1.
     */
    size_t ArraySize(RexxArrayObject a1) { return threadContext->ArraySize(a1); }
    /**
     * Answers the number of items the array holds, empty places not counted. For an object
     * that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayItems(RexxArrayObject a1) { return threadContext->ArrayItems(a1); }
    /**
     * Answers the number of dimensions of the array, and 1 for an array that has none yet. For
     * an object that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayDimension(RexxArrayObject a1) { return threadContext->ArrayDimension(a1); }
    /**
     * Makes an array of one dimension with the given size and no items. A size above
     * 100000000000000000 holds error 93.959, and one that cannot be allocated holds error 5,
     * each raised in the caller when the call returns; the call then answers `NULLOBJECT`.
     */
    RexxArrayObject NewArray(size_t a1) { return threadContext->NewArray(a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject ArrayOfOne(RexxObjectPtr a1) { return threadContext->ArrayOfOne(a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfTwo(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->ArrayOfTwo(a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject ArrayOfThree(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return threadContext->ArrayOfThree(a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfFour(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->ArrayOfFour(a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the object is an instance of `Array` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsArray(RexxObjectPtr a1) { return threadContext->IsArray(a1); }
    /**
     * Answers the address of the buffer's bytes, which the extension may read and write
     * while the buffer lives, or `NULL` where the object is not a buffer.
     */
    POINTER BufferData(RexxBufferObject a1) { return threadContext->BufferData(a1); }
    /**
     * Answers the number of bytes the buffer holds, or 0 where the object is not a buffer.
     */
    size_t BufferLength(RexxBufferObject a1) { return threadContext->BufferLength(a1); }
    /**
     * Makes a `Buffer` that holds the given number of bytes, all of them zero. Where it cannot
     * allocate them, the process aborts.
     */
    RexxBufferObject NewBuffer(wholenumber_t a1) { return threadContext->NewBuffer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Buffer` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsBuffer(RexxObjectPtr a1) { return threadContext->IsBuffer(a1); }
    /**
     * Answers the address the `Pointer` object holds, or `NULL` for any other object.
     */
    POINTER PointerValue(RexxPointerObject a1) { return threadContext->PointerValue(a1); }
    /**
     * Makes a `Pointer` object that holds the address.
     */
    RexxPointerObject NewPointer(POINTER a1) { return threadContext->NewPointer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Pointer` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsPointer(RexxObjectPtr a1) { return threadContext->IsPointer(a1); }
    /**
     * Answers the item of the supplier's current entry, or `.nil` where that place is empty.
     * Past the last entry it answers `NULLOBJECT` and holds error 93.937, which the caller
     * gets when the call returns.
     */
    RexxObjectPtr SupplierItem(RexxSupplierObject a1) { return threadContext->SupplierItem(a1); }
    /**
     * Answers the index of the supplier's current entry, or `.nil` where that place in the
     * indexes is empty, as it is where the supplier has more items than indexes. Past the last
     * entry it answers `NULLOBJECT` and holds error 93.937, which the caller gets when the
     * call returns.
     */
    RexxObjectPtr SupplierIndex(RexxSupplierObject a1) { return threadContext->SupplierIndex(a1); }
    /**
     * Answers 1 (true) where the supplier is at an entry, and 0 (false) where it has moved
     * past its last one.
     */
    logical_t SupplierAvailable(RexxSupplierObject a1) { return threadContext->SupplierAvailable(a1); }
    /**
     * Moves the supplier to its next entry. Past the last entry it holds error 93.937, which
     * the caller gets when the call returns.
     */
    void SupplierNext(RexxSupplierObject a1) { threadContext->SupplierNext(a1); }
    /**
     * Makes a supplier whose entries are the places of the first array, each with the item
     * of the second array at the same place as its index.
     */
    RexxSupplierObject NewSupplier(RexxArrayObject a1, RexxArrayObject a2) { return threadContext->NewSupplier(a1, a2); }
    /**
     * Makes a new, empty stem with the name given, or with the null string as its name where
     * the name is `NULL`.
     */
    RexxStemObject NewStem(CSTRING a1) { return threadContext->NewStem(a1); }
    /**
     * Stores the object in the stem under the tail, which is used as written and not
     * upper-cased. A null tail is the null string. See r[native.threads.members].
     */
    void SetStemElement(RexxStemObject a1, CSTRING a2, RexxObjectPtr a3) { threadContext->SetStemElement(a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail, used as written, or `NULLOBJECT` where
     * it holds none there, even where the stem has a default. A null tail is the null string.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemElement(RexxStemObject a1, CSTRING a2) { return threadContext->GetStemElement(a1, a2); }
    /**
     * Removes the object the stem holds under the tail, used as written. A null tail is the
     * null string. See r[native.threads.members].
     */
    void DropStemElement(RexxStemObject a1, CSTRING a2) { threadContext->DropStemElement(a1, a2); }
    /**
     * Stores the object in the stem under the tail that the index spells as a decimal whole
     * number. See r[native.threads.members].
     */
    void SetStemArrayElement(RexxStemObject a1, size_t a2, RexxObjectPtr a3) { threadContext->SetStemArrayElement(a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail that the index spells as a decimal
     * whole number, or `NULLOBJECT` where it holds none there.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemArrayElement(RexxStemObject a1, size_t a2) { return threadContext->GetStemArrayElement(a1, a2); }
    /**
     * Removes the object the stem holds under the tail that the index spells as a decimal
     * whole number. See r[native.threads.members].
     */
    void DropStemArrayElement(RexxStemObject a1, size_t a2) { threadContext->DropStemArrayElement(a1, a2); }
    /**
     * Answers a new `Directory` with an entry for each tail of the stem that holds an
     * object, the tail as its index. The default is not in it.
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetAllStemElements(RexxStemObject a1) { return threadContext->GetAllStemElements(a1); }
    /**
     * Answers the stem's default value, or the stem's name where it has no default.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemValue(RexxStemObject a1) { return threadContext->GetStemValue(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Stem` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsStem(RexxObjectPtr a1) { return threadContext->IsStem(a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, in the caller once the call returns, replacing any condition the call
     * holds. The call's result is not delivered. A number that names no error raises 98.941
     * instead. See r[native.calls.raise].
     */
    void RaiseException0(size_t a1) { threadContext->RaiseException0(a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException1(size_t a1, RexxObjectPtr a2) { threadContext->RaiseException1(a1, a2); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException2(size_t a1, RexxObjectPtr a2, RexxObjectPtr a3) { threadContext->RaiseException2(a1, a2, a3); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the items of the
     * array as its substitutions, in the caller once the call returns, replacing any condition
     * the call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException(size_t a1, RexxArrayObject a2) { threadContext->RaiseException(a1, a2); }
    /**
     * Raises the condition the name gives, in any case, with the description, additional
     * object and result, at the calling clause once the call has delivered its result. A
     * `SYNTAX` name raises error 93.984 instead (r[native.calls.condition.syntax]), and a
     * description, additional object or result handle the call does not hold raises 93.911.
     * See r[native.calls.condition].
     */
    void RaiseCondition(CSTRING a1, RexxStringObject a2, RexxObjectPtr a3, RexxObjectPtr a4) { threadContext->RaiseCondition(a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the call holds a condition, such as one a message it sent
     * raised, and 0 (false) otherwise. See r[native.calls.send].
     */
    logical_t CheckCondition() { return threadContext->CheckCondition(); }
    /**
     * Answers the condition object, a `Directory`, of the condition the call holds, or
     * `NULLOBJECT` where it holds none. See r[native.calls.send].
     */
    RexxDirectoryObject GetConditionInfo() { return threadContext->GetConditionInfo(); }
    /**
     * Fills the `RexxCondition` record from the condition object's entries, giving the
     * description only where `IsString` counts it a string and the additional object only
     * where it is exactly an `Array`. Its `code` is the error's major number times 1000 plus
     * its minor number, and for `SYNTAX` its `rc` is the major number. See
     * r[native.calls.deviation.173].
     */
    void DecodeConditionInfo(RexxDirectoryObject a1, RexxCondition *a2) { threadContext->DecodeConditionInfo(a1, a2); }
    /**
     * Discards the condition the call holds, so that it is not raised in the caller when the
     * call returns. See r[native.calls.send.cleared].
     */
    void ClearCondition() { threadContext->ClearCondition(); }
    /**
     * Writes the error report of the `SYNTAX` condition the call holds to the trace output
     * and answers the error's major number. Answers 0 where the call holds no condition or
     * one other than `SYNTAX`.
     */
    logical_t DisplayCondition() { return threadContext->DisplayCondition(); }
    /**
     * Answers the address of the `MutableBuffer`'s bytes, writable up to its capacity, or
     * `NULL` where the object is no `MutableBuffer`.
     */
    POINTER MutableBufferData(RexxMutableBufferObject a1) { return threadContext->MutableBufferData(a1); }
    /**
     * Answers the length of the `MutableBuffer`'s data, or 0 where the object is no
     * `MutableBuffer`.
     */
    size_t MutableBufferLength(RexxMutableBufferObject a1) { return threadContext->MutableBufferLength(a1); }
    /**
     * Sets the length of the `MutableBuffer`'s data, capped at its capacity, and answers the
     * length set, or 0 where the object is no `MutableBuffer`. Where the length grows, the new
     * bytes are set to NUL, including any that were written through `MutableBufferData` first.
     */
    size_t SetMutableBufferLength(RexxMutableBufferObject a1, size_t a2) { return threadContext->SetMutableBufferLength(a1, a2); }
    /**
     * Makes an empty `MutableBuffer` whose capacity is the size given and answers it. Where
     * that room cannot be reserved it answers a buffer of capacity 0, with no condition, so
     * check `MutableBufferCapacity` before writing.
     */
    RexxMutableBufferObject NewMutableBuffer(wholenumber_t a1) { return threadContext->NewMutableBuffer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `MutableBuffer` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsMutableBuffer(RexxObjectPtr a1) { return threadContext->IsMutableBuffer(a1); }
    /**
     * Answers the capacity of the `MutableBuffer`, the bytes it can hold without growing, or
     * 0 where the object is no `MutableBuffer`.
     */
    size_t MutableBufferCapacity(RexxMutableBufferObject a1) { return threadContext->MutableBufferCapacity(a1); }
    /**
     * Grows the `MutableBuffer`'s capacity to hold at least the size given, leaving it as it
     * is where it is already that large, and answers the address of its bytes afterwards, or
     * `NULL` where the object is no `MutableBuffer`. Where the room cannot be reserved the
     * capacity stays as it was and the address is still answered, so check
     * `MutableBufferCapacity` before writing.
     */
    POINTER SetMutableBufferCapacity(RexxMutableBufferObject a1, size_t a2) { return threadContext->SetMutableBufferCapacity(a1, a2); }
    /**
     * Answers the name of the variable the `VariableReference` stands for.
     */
    RexxStringObject VariableReferenceName(RexxVariableReferenceObject a1) { return threadContext->VariableReferenceName(a1); }
    /**
     * Answers the value of the variable the `VariableReference` stands for.
     */
    RexxObjectPtr VariableReferenceValue(RexxVariableReferenceObject a1) { return threadContext->VariableReferenceValue(a1); }
    /**
     * Assigns the object to the variable the `VariableReference` stands for.
     */
    void SetVariableReferenceValue(RexxVariableReferenceObject a1, RexxObjectPtr a2) { threadContext->SetVariableReferenceValue(a1, a2); }
    /**
     * Answers 1 (true) where the object is an instance of `VariableReference` itself, not of
     * a subclass, and 0 (false) otherwise.
     */
    logical_t IsVariableReference(RexxObjectPtr a1) { return threadContext->IsVariableReference(a1); }
    /**
     * Stores the object in the `StringTable` under the index the string gives, replacing any
     * item there. A null name is the null string. See r[native.threads.members].
     */
    void StringTablePut(RexxStringTableObject a1, RexxObjectPtr a2, CSTRING a3) { threadContext->StringTablePut(a1, a2, a3); }
    /**
     * Answers the item the `StringTable` holds under the index the string gives, or
     * `NULLOBJECT` where it holds none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableAt(RexxStringTableObject a1, CSTRING a2) { return threadContext->StringTableAt(a1, a2); }
    /**
     * Removes the entry under the index the string gives from the `StringTable` and answers
     * its item, or `NULLOBJECT` where there is none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableRemove(RexxStringTableObject a1, CSTRING a2) { return threadContext->StringTableRemove(a1, a2); }
    /**
     * Makes an empty `StringTable` and answers it.
     */
    RexxStringTableObject NewStringTable() { return threadContext->NewStringTable(); }
    /**
     * Answers 1 (true) where the object is an instance of `StringTable` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsStringTable(RexxObjectPtr a1) { return threadContext->IsStringTable(a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, starting the method search at the scope
     * class as `~name:scope` does, and answers its result, or `NULLOBJECT` where there is none
     * or a condition was raised or thrown. A null name, or an argument array that is null or
     * not an `Array`, sends nothing and answers `NULLOBJECT`. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessageScoped(RexxObjectPtr a1, CSTRING a2, RexxClassObject a3, RexxArrayObject a4) { return threadContext->SendMessageScoped(a1, a2, a3, a4); }
    /**
     * Answers the interpreter instance the thread context belongs to, the same for every
     * activity of that interpreter. See r[native.threads.instance].
     */
    RexxInstance *GetInterpreterInstance() { return threadContext->GetInterpreterInstance(); }
    /**
     * Raises the condition the condition object, a `Directory`, describes, at the calling
     * clause once the call returns, keeping the object's other entries in the condition object
     * it gets. A null handle or one the call does not hold raises 93.911, an object that is
     * not exactly a `Directory` raises 93.948, and one that describes no condition raises
     * 93.983. See r[native.calls.condition-object] and
     * r[native.calls.condition-object.checks].
     */
    void RaiseConditionObject(RexxDirectoryObject a1) { threadContext->RaiseConditionObject(a1); }
    /**
     * Throws the condition the condition object, a `Directory`, describes, as `Throw` does,
     * but returns: the routine goes on and the condition is thrown when it returns. An object
     * that fails the checks of `RaiseConditionObject` raises that error, not thrown. Available
     * from `THREAD_INTERFACE_VERSION_5_3_0`. See r[native.calls.throw-object].
     */
    void ThrowObject(RexxDirectoryObject a1) { threadContext->ThrowObject(a1); }
    /**
     * Answers the address the object's `CSELF` variable holds, a `Pointer`'s value or a
     * `Buffer`'s data, looking in the variables of the scope class and then of the scopes
     * after it in the object's class order, mixins included, and stopping at the first that
     * has a `CSELF` variable. Answers `NULL` where none has one, or the one found holds
     * neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->ObjectToCSelf(a1, a2); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumber(wholenumber_t a1) { return threadContext->WholeNumber(a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr Uintptr(uintptr_t a1) { return threadContext->Uintptr(a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr Intptr(intptr_t a1) { return threadContext->Intptr(a1); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSize(size_t a1) { return threadContext->StringSize(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t WholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return threadContext->WholeNumber(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t StringSize(RexxObjectPtr a1, size_t *a2) { return threadContext->StringSize(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64(int64_t a1) { return threadContext->Int64(a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64(uint64_t a1) { return threadContext->UnsignedInt64(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int64(RexxObjectPtr a1, int64_t *a2) { return threadContext->Int64(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return threadContext->UnsignedInt64(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32(int32_t a1) { return threadContext->Int32(a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32(uint32_t a1) { return threadContext->UnsignedInt32(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int32(RexxObjectPtr a1, int32_t *a2) { return threadContext->Int32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return threadContext->UnsignedInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Uintptr(RexxObjectPtr a1, uintptr_t *a2) { return threadContext->Uintptr(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Intptr(RexxObjectPtr a1, intptr_t *a2) { return threadContext->Intptr(a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t Logical(RexxObjectPtr a1, logical_t *a2) { return threadContext->Logical(a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr Logical(logical_t a1) { return threadContext->Logical(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr Double(double a1) { return threadContext->Double(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Double(RexxObjectPtr a1, double *a2) { return threadContext->Double(a1, a2); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING CString(RexxObjectPtr a1) { return threadContext->CString(a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject String(CSTRING a1, size_t a2) { return threadContext->String(a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject String(CSTRING a1) { return threadContext->String(a1); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject CString(CSTRING a1) { return threadContext->CString(a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject Array(RexxObjectPtr a1) { return threadContext->Array(a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->Array(a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return threadContext->Array(a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->Array(a1, a2, a3, a4); }
    /**
     * The `.nil` object.
     */
    RexxObjectPtr Nil() { return threadContext->Nil(); }
    /**
     * The `.true` object, the string `1`.
     */
    RexxObjectPtr True() { return threadContext->True(); }
    /**
     * The `.false` object, the string `0`.
     */
    RexxObjectPtr False() { return threadContext->False(); }
    /**
     * The null string, the string of length 0.
     */
    RexxStringObject NullString() { return threadContext->NullString(); }
    /**
     * Answers the version of the interpreter, `REXX_CURRENT_INTERPRETER_VERSION`, in the
     * form `0x00xxyyzz`. See r[native.header.versions].
     */
    size_t InterpreterVersion() { return threadContext->InterpreterVersion(); }
    /**
     * Answers the language level the interpreter implements, `REXX_CURRENT_LANGUAGE_LEVEL`,
     * in the form `0x0000mmnn`. See r[native.header.versions].
     */
    size_t LanguageLevel() { return threadContext->LanguageLevel(); }
    /**
     * Makes the handler, of type `DIRECT_COMMAND_ENVIRONMENT` or
     * `REDIRECTING_COMMAND_ENVIRONMENT`, run the commands sent to the environment name, in any
     * case, in place of the one it had. Any other type, a null name or a null handler
     * registers nothing. See r[native.handlers.add].
     */
    void AddCommandEnvironment(const char *a1, REXXPFN a2, int a3) { threadContext->AddCommandEnvironment(a1, a2, a3); }
    /**
     * Adds the handler as `AddCommandEnvironment` does, but over the one in use under the
     * name, which `.CommandHandler~deregister` uncovers again. Answers `true` where it was
     * added, and `false` otherwise. See r[native.handlers.add].
     */
    logical_t StackCommandEnvironment(const char *a1, REXXPFN a2, int a3) { return threadContext->StackCommandEnvironment(a1, a2, a3); }
    /**
     * The pointer the `APPLICATION_DATA` option of `RexxCreateInterpreter`
     * gave the instance, or null where it gave none.
     */
    POINTER GetApplicationData() { return threadContext->GetApplicationData(); }
#endif
};

/**
 * `RexxExitContext_`.
 */
struct RexxExitContext_ {
    /**
     * The thread context of the thread the handler runs on, set by the interpreter.
     * The context's thread context methods call through it.
     */
    RexxThreadContext *threadContext;
    /**
     * The exit context's interface table, set by the interpreter. Most C++ methods of the
     * context call a member of this table, not always the one of the same name. See
     * r[native.header.context-methods].
     */
    ExitContextInterface *functions;
    /**
     * Unused by exits and command handlers; the interpreter leaves it NULL.
     */
    ValueDescriptor *arguments;
#ifdef __cplusplus
    /**
     * Assigns the value to the variable the name gives, in any case, of the Rexx code the
     * handler was called for, a stem or compound name included. A `NULLOBJECT` value assigns
     * nothing. See r[native.handlers.context].
     */
    void SetContextVariable(CSTRING a1, RexxObjectPtr a2) { functions->SetContextVariable(this, a1, a2); }
    /**
     * Answers the value of the variable the name gives, in any case, of the Rexx code the
     * handler was called for, a compound name included, or `NULLOBJECT` where it has none. A
     * symbol that starts with a digit, a number, one whose `E` lacks digits, such as `.5E`,
     * and a single period answer themselves as a String. An environment symbol such as `.nil`,
     * and a name that is no symbol, answer `NULLOBJECT`. See r[native.handlers.context] and
     * r[native.calls.variables.symbols].
     */
    RexxObjectPtr GetContextVariable(CSTRING a1) { return functions->GetContextVariable(this, a1); }
    /**
     * Drops the variable the name gives, in any case, of the Rexx code the handler was called
     * for, a stem or compound name included. See r[native.handlers.context].
     */
    void DropContextVariable(CSTRING a1) { functions->DropContextVariable(this, a1); }
    /**
     * Answers a `Directory` of the variables of the Rexx code the handler was called for and
     * their values.
     */
    RexxDirectoryObject GetAllContextVariables() { return functions->GetAllContextVariables(this); }
    /**
     * Answers the `RexxContext` object of the Rexx code the handler was called for, the one
     * `.context` gives there.
     */
    RexxObjectPtr GetCallerContext() { return functions->GetCallerContext(this); }
    /**
     * Answers a `VariableReference` to the variable the name gives, in any case, of the Rexx
     * code the handler was called for, or `NULLOBJECT` where the name is no simple or stem
     * variable name.
     */
    RexxVariableReferenceObject GetContextVariableReference(CSTRING a1) { return functions->GetContextVariableReference(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, and leaves the handler at once: the call does not return. Only the thread
     * that runs the call may call it.
     */
    void ThrowException0(size_t a1) { functions->ThrowException0(this, a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, and leaves the handler at once: the call does not return. Only the
     * thread that runs the call may call it.
     */
    void ThrowException1(size_t a1, RexxObjectPtr a2) { functions->ThrowException1(this, a1, a2); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, and leaves the handler at once: the call does not return. Only the
     * thread that runs the call may call it.
     */
    void ThrowException2(size_t a1, RexxObjectPtr a2, RexxObjectPtr a3) { functions->ThrowException2(this, a1, a2, a3); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
     * items as its substitutions, and leaves the handler at once: the call does not return.
     * Only the thread that runs the call may call it.
     */
    void ThrowException(size_t a1, RexxArrayObject a2) { functions->ThrowException(this, a1, a2); }
    /**
     * Raises the condition the name gives, with the description, additional object and result
     * where given, and leaves the handler at once: the call does not return. From a command
     * handler, RC is then set as for a handler that answers `NULLOBJECT`. A `SYNTAX` name
     * raises error 93.984 instead. Only the thread that runs the call may call it.
     */
    void ThrowCondition(CSTRING a1, RexxStringObject a2, RexxObjectPtr a3, RexxObjectPtr a4) { functions->ThrowCondition(this, a1, a2, a3, a4); }
    /**
     * Throws the condition the name gives, with the RC, description and additional object
     * where given, at the clause that issued the command or that the exit was called for, and
     * does not return. From a command handler it leaves RC unset. Available from
     * `EXIT_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
     * r[native.calls.throw.handler] and r[native.calls.throw.exit]. Only the thread that runs
     * the call may call it.
     */
    void Throw(CSTRING a1, RexxObjectPtr a2, RexxStringObject a3, RexxObjectPtr a4) { functions->Throw(this, a1, a2, a3, a4); }
    /**
     * Holds the object until `ReleaseGlobalReference` releases it, so that its handle stays
     * valid in later native calls, and answers that handle, or `NULLOBJECT` where the handle
     * names no object. Each request adds a hold: an object requested twice answers the same
     * handle and stays held until it has been released twice.
     */
    RexxObjectPtr RequestGlobalReference(RexxObjectPtr a1) { return threadContext->RequestGlobalReference(a1); }
    /**
     * Releases one hold that `RequestGlobalReference` took; once each request has been
     * released, the object can be collected when nothing else holds it. The handle still
     * names the object until it is collected. A handle that names no global reference is
     * ignored.
     */
    void ReleaseGlobalReference(RexxObjectPtr a1) { threadContext->ReleaseGlobalReference(a1); }
    /**
     * Drops the local reference that keeps the object alive, so that it can be collected once
     * nothing else holds it. The handle still names the object until it is collected. On an
     * attached thread's context it also drops the copies made for the object, so an address
     * that `StringData`, `ObjectToStringValue` or `BufferStringData` answered for it is no
     * longer valid.
     */
    void ReleaseLocalReference(RexxObjectPtr a1) { threadContext->ReleaseLocalReference(a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, and answers its result, or `NULLOBJECT`
     * where there is none or a condition was raised or thrown. A null array, or an object that
     * is not an `Array`, sends nothing and answers `NULLOBJECT` with no condition. See
     * r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage(RexxObjectPtr a1, CSTRING a2, RexxArrayObject a3) { return threadContext->SendMessage(a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with no arguments and
     * answers its result, or `NULLOBJECT` where there is none or a condition was raised or
     * thrown. See r[native.calls.send] and r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage0(RexxObjectPtr a1, CSTRING a2) { return threadContext->SendMessage0(a1, a2); }
    /**
     * Sends the message named by the string, in any case, to the object with one argument,
     * omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where there is
     * none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage1(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3) { return threadContext->SendMessage1(a1, a2, a3); }
    /**
     * Sends the message named by the string, in any case, to the object with two arguments,
     * each omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised or thrown. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessage2(RexxObjectPtr a1, CSTRING a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->SendMessage2(a1, a2, a3, a4); }
    /**
     * Answers the directory that `.local` names.
     */
    RexxDirectoryObject GetLocalEnvironment() { return threadContext->GetLocalEnvironment(); }
    /**
     * Answers the directory that `.environment` names.
     */
    RexxDirectoryObject GetGlobalEnvironment() { return threadContext->GetGlobalEnvironment(); }
    /**
     * Answers whether the object is an instance of the class, as the built-in `isInstanceOf`
     * method decides (an override does not run), and `false` where the handle names no object.
     * A handle that is not a class answers `false` and holds error 88.914, which the caller
     * gets when the call returns. See r[native.threads.members].
     */
    logical_t IsInstanceOf(RexxObjectPtr a1, RexxClassObject a2) { return threadContext->IsInstanceOf(a1, a2); }
    /**
     * Answers whether the object is an instance of the class that the name names, found as
     * `FindClass` finds it, and `false` where the name names no class.
     * See r[native.threads.members].
     */
    logical_t IsOfType(RexxObjectPtr a1, CSTRING a2) { return threadContext->IsOfType(a1, a2); }
    /**
     * Answers whether the object has a method for the name, in any case, as the built-in
     * `hasMethod` method decides (an override does not run). See r[native.threads.members].
     */
    logical_t HasMethod(RexxObjectPtr a1, CSTRING a2) { return threadContext->HasMethod(a1, a2); }
    /**
     * Loads the package that the name resolves to by the program search, runs its prologue
     * and answers it, or `NULLOBJECT` where loading raised a condition. A package already
     * loaded under the name is answered again without loading it anew.
     */
    RexxPackageObject LoadPackage(CSTRING a1) { return threadContext->LoadPackage(a1); }
    /**
     * Loads a package from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition. A package
     * already loaded under the name is answered as it is.
     */
    RexxPackageObject LoadPackageFromData(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->LoadPackageFromData(a1, a2, a3); }
    /**
     * Loads the native library of the given name, as a package's `loadLibrary` method does,
     * and answers `true` where it is loaded, or `false` where it is not found or its version
     * check or loader raised a condition. A library already loaded is not loaded again. Where
     * the loader leaves by a `Throw` member, this call does not return either, and the calling
     * extension is left too.
     */
    logical_t LoadLibrary(CSTRING a1) { return threadContext->LoadLibrary(a1); }
    /**
     * Registers the package entry as the native library of the given name, running its loader,
     * and answers `true`. Answers `false` where a library of that name is held already, the
     * entry is null, or its version check or loader raised a condition. Where the loader
     * leaves by a `Throw` member, this call does not return either, and the calling extension
     * is left too.
     */
    logical_t RegisterLibrary(CSTRING a1, RexxPackageEntry *a2) { return threadContext->RegisterLibrary(a1, a2); }
    /**
     * Answers the class that the name, in any case, names in the context of the running
     * native call, or `NULLOBJECT` where it names no class.
     */
    RexxClassObject FindClass(CSTRING a1) { return threadContext->FindClass(a1); }
    /**
     * Answers the class that the name, in any case, names in the package, as the built-in
     * `findClass` method of a package finds it, or `NULLOBJECT` where it finds no class. An
     * object that is not a `Package` answers `NULLOBJECT` and holds error 97.1. See
     * r[native.threads.members].
     */
    RexxClassObject FindPackageClass(RexxPackageObject a1, CSTRING a2) { return threadContext->FindPackageClass(a1, a2); }
    /**
     * Answers a table of the routines that the package holds, public or not, by name, as the
     * built-in `routines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageRoutines(RexxPackageObject a1) { return threadContext->GetPackageRoutines(a1); }
    /**
     * Answers a table of the public routines of the package, by name, as the built-in
     * `publicRoutines` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicRoutines(RexxPackageObject a1) { return threadContext->GetPackagePublicRoutines(a1); }
    /**
     * Answers a table of the classes that the package holds, public or not, by name, as the
     * built-in `classes` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackageClasses(RexxPackageObject a1) { return threadContext->GetPackageClasses(a1); }
    /**
     * Answers a table of the public classes of the package, by name, as the built-in
     * `publicClasses` method of a package answers it (an override does not run). See
     * r[native.threads.members].
     */
    RexxDirectoryObject GetPackagePublicClasses(RexxPackageObject a1) { return threadContext->GetPackagePublicClasses(a1); }
    /**
     * Answers a table of the methods that the package defines outside any class, by name, as
     * the built-in `definedMethods` method of a package answers it (an override does not run).
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetPackageMethods(RexxPackageObject a1) { return threadContext->GetPackageMethods(a1); }
    /**
     * Runs the routine with the items of the array as its arguments, or with none for a null
     * array, and answers its result, or `NULLOBJECT` where there is none or a condition was
     * raised or thrown. See r[native.calls.send.thrown].
     */
    RexxObjectPtr CallRoutine(RexxRoutineObject a1, RexxArrayObject a2) { return threadContext->CallRoutine(a1, a2); }
    /**
     * Runs the program file that the name resolves to, with the items of the array as its
     * arguments, or with none for a null array, and answers its result, or `NULLOBJECT` where
     * there is none or a condition was raised, such as error 3.901 where no program is found.
     * An argument array that is not an `Array` runs nothing.
     */
    RexxObjectPtr CallProgram(CSTRING a1, RexxArrayObject a2) { return threadContext->CallProgram(a1, a2); }
    /**
     * Makes a `Method` from the source text of the given length under the given name and
     * answers it, or `NULLOBJECT` where compiling it raised a condition.
     */
    RexxMethodObject NewMethod(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->NewMethod(a1, a2, a3); }
    /**
     * Makes a `Routine` from the source text or compiled image of the given length under the
     * given name and answers it, or `NULLOBJECT` where that raised a condition.
     */
    RexxRoutineObject NewRoutine(CSTRING a1, CSTRING a2, size_t a3) { return threadContext->NewRoutine(a1, a2, a3); }
    /**
     * Answers whether the object is a `Routine`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsRoutine(RexxObjectPtr a1) { return threadContext->IsRoutine(a1); }
    /**
     * Answers whether the object is a `Method`, an instance of a subclass included, and
     * `false` where the handle names no object.
     */
    logical_t IsMethod(RexxObjectPtr a1) { return threadContext->IsMethod(a1); }
    /**
     * Answers the package of the routine, as the routine's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetRoutinePackage(RexxRoutineObject a1) { return threadContext->GetRoutinePackage(a1); }
    /**
     * Answers the package of the method, as the method's own `package` method answers it.
     * See r[native.threads.members].
     */
    RexxPackageObject GetMethodPackage(RexxMethodObject a1) { return threadContext->GetMethodPackage(a1); }
    /**
     * Answers the address that a `Pointer` or a `Buffer` in the object's `CSELF` variable
     * holds, or `NULL` where the object has no `CSELF` variable or it holds neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1) { return threadContext->ObjectToCSelf(a1); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumberToObject(wholenumber_t a1) { return threadContext->WholeNumberToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr UintptrToObject(uintptr_t a1) { return threadContext->UintptrToObject(a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr IntptrToObject(intptr_t a1) { return threadContext->IntptrToObject(a1); }
    /**
     * Converts the descriptor's value, read as its type, to an object as a routine's result
     * of that type is converted. Answers `NULLOBJECT` where the descriptor is null, its type
     * is special, optional or unknown, or it holds a null object or `CSTRING`.
     */
    RexxObjectPtr ValueToObject(ValueDescriptor *a1) { return threadContext->ValueToObject(a1); }
    /**
     * Answers an Array of the given number of items, each the object `ValueToObject` makes of
     * the descriptor at that position, with an empty slot where it makes none. A null
     * descriptor pointer with a count other than 0 answers `NULLOBJECT`.
     */
    RexxArrayObject ValuesToObject(ValueDescriptor *a1, size_t a2) { return threadContext->ValuesToObject(a1, a2); }
    /**
     * Converts the object as an argument of the descriptor's type is converted and stores it
     * in the descriptor's value, leaving type and flags. Answers 0 (false), clearing any
     * condition, where it does not convert or the type is special, optional or unknown.
     */
    logical_t ObjectToValue(RexxObjectPtr a1, ValueDescriptor *a2) { return threadContext->ObjectToValue(a1, a2); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSizeToObject(size_t a1) { return threadContext->StringSizeToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToWholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return threadContext->ObjectToWholeNumber(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToStringSize(RexxObjectPtr a1, size_t *a2) { return threadContext->ObjectToStringSize(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64ToObject(int64_t a1) { return threadContext->Int64ToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64ToObject(uint64_t a1) { return threadContext->UnsignedInt64ToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt64(RexxObjectPtr a1, int64_t *a2) { return threadContext->ObjectToInt64(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return threadContext->ObjectToUnsignedInt64(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32ToObject(int32_t a1) { return threadContext->Int32ToObject(a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32ToObject(uint32_t a1) { return threadContext->UnsignedInt32ToObject(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToInt32(RexxObjectPtr a1, int32_t *a2) { return threadContext->ObjectToInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return threadContext->ObjectToUnsignedInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToUintptr(RexxObjectPtr a1, uintptr_t *a2) { return threadContext->ObjectToUintptr(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t ObjectToIntptr(RexxObjectPtr a1, intptr_t *a2) { return threadContext->ObjectToIntptr(a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToLogical(RexxObjectPtr a1, logical_t *a2) { return threadContext->ObjectToLogical(a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr LogicalToObject(logical_t a1) { return threadContext->LogicalToObject(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr DoubleToObject(double a1) { return threadContext->DoubleToObject(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to the given number of significant digits
     * and answers it; a value that is not a number becomes `nan`, `+infinity` or
     * `-infinity`.
     */
    RexxObjectPtr DoubleToObjectWithPrecision(double a1, size_t a2) { return threadContext->DoubleToObjectWithPrecision(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t ObjectToDouble(RexxObjectPtr a1, double *a2) { return threadContext->ObjectToDouble(a1, a2); }
    /**
     * Answers the object's string value as a String, the object itself where it is one, or
     * `NULLOBJECT` where getting the string value raises a condition.
     */
    RexxStringObject ObjectToString(RexxObjectPtr a1) { return threadContext->ObjectToString(a1); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING ObjectToStringValue(RexxObjectPtr a1) { return threadContext->ObjectToStringValue(a1); }
    /**
     * Copies the string's bytes from the one-based offset into the buffer, at most the
     * buffer's length, and answers how many it copied: 0 where the offset is 0 or past the
     * end, the buffer is null or the object is not a string.
     */
    size_t StringGet(RexxStringObject a1, size_t a2, POINTER a3, size_t a4) { return threadContext->StringGet(a1, a2, a3, a4); }
    /**
     * Answers the number of bytes in the string, or 0 where the object is not a string.
     */
    size_t StringLength(RexxStringObject a1) { return threadContext->StringLength(a1); }
    /**
     * Answers the address of the string's bytes followed by a NUL, the same address each time
     * for the same string, or `NULL` where the object is not a string. The address stays valid
     * until the call ends, or on an attached thread until it detaches or releases the object's
     * local reference.
     */
    CSTRING StringData(RexxStringObject a1) { return threadContext->StringData(a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject NewString(CSTRING a1, size_t a2) { return threadContext->NewString(a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject NewStringFromAsciiz(CSTRING a1) { return threadContext->NewStringFromAsciiz(a1); }
    /**
     * Answers the string with its ASCII letters in uppercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringUpper(RexxStringObject a1) { return threadContext->StringUpper(a1); }
    /**
     * Answers the string with its ASCII letters in lowercase: a new String, the same string
     * where nothing changes, or `NULLOBJECT` where the object is not a string.
     */
    RexxStringObject StringLower(RexxStringObject a1) { return threadContext->StringLower(a1); }
    /**
     * Answers 1 (true) where the object is an instance of String itself, and 0 (false) for
     * any other object, an instance of a subclass of String included. See
     * r[native.calls.isstring].
     */
    logical_t IsString(RexxObjectPtr a1) { return threadContext->IsString(a1); }
    /**
     * Makes a String of the given length, its bytes zeros, whose value the extension writes
     * through `BufferStringData` and then sets with `FinishBufferString`.
     */
    RexxBufferStringObject NewBufferString(size_t a1) { return threadContext->NewBufferString(a1); }
    /**
     * Answers the length the buffer string was made with, or the length a `FinishBufferString`
     * gave it once one has; the byte length of any other string; or 0 where the object is not
     * a string.
     */
    size_t BufferStringLength(RexxBufferStringObject a1) { return threadContext->BufferStringLength(a1); }
    /**
     * Answers the address through which the extension writes the buffer string's bytes, or
     * `NULL` where the object is not a string that `NewBufferString` made. The address stays
     * valid until the call ends, or on an attached thread until it detaches or releases the
     * object's local reference.
     */
    POINTER BufferStringData(RexxBufferStringObject a1) { return threadContext->BufferStringData(a1); }
    /**
     * Makes the first given number of bytes written through `BufferStringData`, at most the
     * string's length, its value, and answers the same string. A later call can only shorten
     * it. A string that `NewBufferString` did not make is answered unchanged.
     */
    RexxStringObject FinishBufferString(RexxBufferStringObject a1, size_t a2) { return threadContext->FinishBufferString(a1, a2); }
    /**
     * Stores the object in the directory under the name, replacing any entry it had there. A
     * null name is the null string. See r[native.threads.members].
     */
    void DirectoryPut(RexxDirectoryObject a1, RexxObjectPtr a2, CSTRING a3) { threadContext->DirectoryPut(a1, a2, a3); }
    /**
     * Answers the object the directory holds under the name, or `NULLOBJECT` where it has no
     * entry there. A null name is the null string. See r[native.threads.members].
     */
    RexxObjectPtr DirectoryAt(RexxDirectoryObject a1, CSTRING a2) { return threadContext->DirectoryAt(a1, a2); }
    /**
     * Removes the entry under the name from the directory and answers the object it held, or
     * `NULLOBJECT` where it had none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr DirectoryRemove(RexxDirectoryObject a1, CSTRING a2) { return threadContext->DirectoryRemove(a1, a2); }
    /**
     * Makes a new, empty `Directory`.
     */
    RexxDirectoryObject NewDirectory() { return threadContext->NewDirectory(); }
    /**
     * Answers 1 (true) where the object is an instance of `Directory` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsDirectory(RexxObjectPtr a1) { return threadContext->IsDirectory(a1); }
    /**
     * Answers the item at the index of the array, counting from 1, or `NULLOBJECT` where it
     * holds none there. An index of 0 answers `NULLOBJECT` and holds error 93.907, which the
     * caller gets when the call returns. See r[native.threads.members].
     */
    RexxObjectPtr ArrayAt(RexxArrayObject a1, size_t a2) { return threadContext->ArrayAt(a1, a2); }
    /**
     * Stores the object in the array at the index, counting from 1. An index of 0 stores
     * nothing and holds error 93.907, which the caller gets when the call returns. See
     * r[native.threads.members].
     */
    void ArrayPut(RexxArrayObject a1, RexxObjectPtr a2, size_t a3) { threadContext->ArrayPut(a1, a2, a3); }
    /**
     * Puts the object at the index after the highest one that holds an item and answers that
     * index, or 0 where the append fails. See r[native.threads.members].
     */
    size_t ArrayAppend(RexxArrayObject a1, RexxObjectPtr a2) { return threadContext->ArrayAppend(a1, a2); }
    /**
     * Appends a string made of the given number of bytes at the address, as `ArrayAppend`
     * does, and answers its index. A `NULL` address with a nonzero length appends nothing
     * and answers 0. See r[native.threads.members].
     */
    size_t ArrayAppendString(RexxArrayObject a1, CSTRING a2, size_t a3) { return threadContext->ArrayAppendString(a1, a2, a3); }
    /**
     * Answers the number of places the array has, empty ones included. For an object that is
     * not an array it answers 0 and holds error 97.1.
     */
    size_t ArraySize(RexxArrayObject a1) { return threadContext->ArraySize(a1); }
    /**
     * Answers the number of items the array holds, empty places not counted. For an object
     * that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayItems(RexxArrayObject a1) { return threadContext->ArrayItems(a1); }
    /**
     * Answers the number of dimensions of the array, and 1 for an array that has none yet. For
     * an object that is not an array it answers 0 and holds error 97.1.
     */
    size_t ArrayDimension(RexxArrayObject a1) { return threadContext->ArrayDimension(a1); }
    /**
     * Makes an array of one dimension with the given size and no items. A size above
     * 100000000000000000 holds error 93.959, and one that cannot be allocated holds error 5,
     * each raised in the caller when the call returns; the call then answers `NULLOBJECT`.
     */
    RexxArrayObject NewArray(size_t a1) { return threadContext->NewArray(a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject ArrayOfOne(RexxObjectPtr a1) { return threadContext->ArrayOfOne(a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfTwo(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->ArrayOfTwo(a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject ArrayOfThree(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return threadContext->ArrayOfThree(a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject ArrayOfFour(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->ArrayOfFour(a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the object is an instance of `Array` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsArray(RexxObjectPtr a1) { return threadContext->IsArray(a1); }
    /**
     * Answers the address of the buffer's bytes, which the extension may read and write
     * while the buffer lives, or `NULL` where the object is not a buffer.
     */
    POINTER BufferData(RexxBufferObject a1) { return threadContext->BufferData(a1); }
    /**
     * Answers the number of bytes the buffer holds, or 0 where the object is not a buffer.
     */
    size_t BufferLength(RexxBufferObject a1) { return threadContext->BufferLength(a1); }
    /**
     * Makes a `Buffer` that holds the given number of bytes, all of them zero. Where it cannot
     * allocate them, the process aborts.
     */
    RexxBufferObject NewBuffer(wholenumber_t a1) { return threadContext->NewBuffer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Buffer` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsBuffer(RexxObjectPtr a1) { return threadContext->IsBuffer(a1); }
    /**
     * Answers the address the `Pointer` object holds, or `NULL` for any other object.
     */
    POINTER PointerValue(RexxPointerObject a1) { return threadContext->PointerValue(a1); }
    /**
     * Makes a `Pointer` object that holds the address.
     */
    RexxPointerObject NewPointer(POINTER a1) { return threadContext->NewPointer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Pointer` itself, and 0 (false)
     * for any other object, an instance of a subclass included.
     */
    logical_t IsPointer(RexxObjectPtr a1) { return threadContext->IsPointer(a1); }
    /**
     * Answers the item of the supplier's current entry, or `.nil` where that place is empty.
     * Past the last entry it answers `NULLOBJECT` and holds error 93.937, which the caller
     * gets when the call returns.
     */
    RexxObjectPtr SupplierItem(RexxSupplierObject a1) { return threadContext->SupplierItem(a1); }
    /**
     * Answers the index of the supplier's current entry, or `.nil` where that place in the
     * indexes is empty, as it is where the supplier has more items than indexes. Past the last
     * entry it answers `NULLOBJECT` and holds error 93.937, which the caller gets when the
     * call returns.
     */
    RexxObjectPtr SupplierIndex(RexxSupplierObject a1) { return threadContext->SupplierIndex(a1); }
    /**
     * Answers 1 (true) where the supplier is at an entry, and 0 (false) where it has moved
     * past its last one.
     */
    logical_t SupplierAvailable(RexxSupplierObject a1) { return threadContext->SupplierAvailable(a1); }
    /**
     * Moves the supplier to its next entry. Past the last entry it holds error 93.937, which
     * the caller gets when the call returns.
     */
    void SupplierNext(RexxSupplierObject a1) { threadContext->SupplierNext(a1); }
    /**
     * Makes a supplier whose entries are the places of the first array, each with the item
     * of the second array at the same place as its index.
     */
    RexxSupplierObject NewSupplier(RexxArrayObject a1, RexxArrayObject a2) { return threadContext->NewSupplier(a1, a2); }
    /**
     * Makes a new, empty stem with the name given, or with the null string as its name where
     * the name is `NULL`.
     */
    RexxStemObject NewStem(CSTRING a1) { return threadContext->NewStem(a1); }
    /**
     * Stores the object in the stem under the tail, which is used as written and not
     * upper-cased. A null tail is the null string. See r[native.threads.members].
     */
    void SetStemElement(RexxStemObject a1, CSTRING a2, RexxObjectPtr a3) { threadContext->SetStemElement(a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail, used as written, or `NULLOBJECT` where
     * it holds none there, even where the stem has a default. A null tail is the null string.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemElement(RexxStemObject a1, CSTRING a2) { return threadContext->GetStemElement(a1, a2); }
    /**
     * Removes the object the stem holds under the tail, used as written. A null tail is the
     * null string. See r[native.threads.members].
     */
    void DropStemElement(RexxStemObject a1, CSTRING a2) { threadContext->DropStemElement(a1, a2); }
    /**
     * Stores the object in the stem under the tail that the index spells as a decimal whole
     * number. See r[native.threads.members].
     */
    void SetStemArrayElement(RexxStemObject a1, size_t a2, RexxObjectPtr a3) { threadContext->SetStemArrayElement(a1, a2, a3); }
    /**
     * Answers the object the stem holds under the tail that the index spells as a decimal
     * whole number, or `NULLOBJECT` where it holds none there.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemArrayElement(RexxStemObject a1, size_t a2) { return threadContext->GetStemArrayElement(a1, a2); }
    /**
     * Removes the object the stem holds under the tail that the index spells as a decimal
     * whole number. See r[native.threads.members].
     */
    void DropStemArrayElement(RexxStemObject a1, size_t a2) { threadContext->DropStemArrayElement(a1, a2); }
    /**
     * Answers a new `Directory` with an entry for each tail of the stem that holds an
     * object, the tail as its index. The default is not in it.
     * See r[native.threads.members].
     */
    RexxDirectoryObject GetAllStemElements(RexxStemObject a1) { return threadContext->GetAllStemElements(a1); }
    /**
     * Answers the stem's default value, or the stem's name where it has no default.
     * See r[native.threads.members].
     */
    RexxObjectPtr GetStemValue(RexxStemObject a1) { return threadContext->GetStemValue(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `Stem` itself, and 0 (false) for
     * any other object, an instance of a subclass included.
     */
    logical_t IsStem(RexxObjectPtr a1) { return threadContext->IsStem(a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
     * substitutions, in the caller once the call returns, replacing any condition the call
     * holds. The call's result is not delivered. A number that names no error raises 98.941
     * instead. See r[native.calls.raise].
     */
    void RaiseException0(size_t a1) { threadContext->RaiseException0(a1); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
     * its one substitution, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException1(size_t a1, RexxObjectPtr a2) { threadContext->RaiseException1(a1, a2); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
     * as its substitutions, in the caller once the call returns, replacing any condition the
     * call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException2(size_t a1, RexxObjectPtr a2, RexxObjectPtr a3) { threadContext->RaiseException2(a1, a2, a3); }
    /**
     * Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the items of the
     * array as its substitutions, in the caller once the call returns, replacing any condition
     * the call holds. The call's result is not delivered. A number that names no error raises
     * 98.941 instead. See r[native.calls.raise].
     */
    void RaiseException(size_t a1, RexxArrayObject a2) { threadContext->RaiseException(a1, a2); }
    /**
     * Raises the condition the name gives, in any case, with the description, additional
     * object and result, at the calling clause once the call has delivered its result. A
     * `SYNTAX` name raises error 93.984 instead (r[native.calls.condition.syntax]), and a
     * description, additional object or result handle the call does not hold raises 93.911.
     * See r[native.calls.condition].
     */
    void RaiseCondition(CSTRING a1, RexxStringObject a2, RexxObjectPtr a3, RexxObjectPtr a4) { threadContext->RaiseCondition(a1, a2, a3, a4); }
    /**
     * Answers 1 (true) where the call holds a condition, such as one a message it sent
     * raised, and 0 (false) otherwise. See r[native.calls.send].
     */
    logical_t CheckCondition() { return threadContext->CheckCondition(); }
    /**
     * Answers the condition object, a `Directory`, of the condition the call holds, or
     * `NULLOBJECT` where it holds none. See r[native.calls.send].
     */
    RexxDirectoryObject GetConditionInfo() { return threadContext->GetConditionInfo(); }
    /**
     * Fills the `RexxCondition` record from the condition object's entries, giving the
     * description only where `IsString` counts it a string and the additional object only
     * where it is exactly an `Array`. Its `code` is the error's major number times 1000 plus
     * its minor number, and for `SYNTAX` its `rc` is the major number. See
     * r[native.calls.deviation.173].
     */
    void DecodeConditionInfo(RexxDirectoryObject a1, RexxCondition *a2) { threadContext->DecodeConditionInfo(a1, a2); }
    /**
     * Discards the condition the call holds, so that it is not raised in the caller when the
     * call returns. See r[native.calls.send.cleared].
     */
    void ClearCondition() { threadContext->ClearCondition(); }
    /**
     * Writes the error report of the `SYNTAX` condition the call holds to the trace output
     * and answers the error's major number. Answers 0 where the call holds no condition or
     * one other than `SYNTAX`.
     */
    logical_t DisplayCondition() { return threadContext->DisplayCondition(); }
    /**
     * Answers the address of the `MutableBuffer`'s bytes, writable up to its capacity, or
     * `NULL` where the object is no `MutableBuffer`.
     */
    POINTER MutableBufferData(RexxMutableBufferObject a1) { return threadContext->MutableBufferData(a1); }
    /**
     * Answers the length of the `MutableBuffer`'s data, or 0 where the object is no
     * `MutableBuffer`.
     */
    size_t MutableBufferLength(RexxMutableBufferObject a1) { return threadContext->MutableBufferLength(a1); }
    /**
     * Sets the length of the `MutableBuffer`'s data, capped at its capacity, and answers the
     * length set, or 0 where the object is no `MutableBuffer`. Where the length grows, the new
     * bytes are set to NUL, including any that were written through `MutableBufferData` first.
     */
    size_t SetMutableBufferLength(RexxMutableBufferObject a1, size_t a2) { return threadContext->SetMutableBufferLength(a1, a2); }
    /**
     * Makes an empty `MutableBuffer` whose capacity is the size given and answers it. Where
     * that room cannot be reserved it answers a buffer of capacity 0, with no condition, so
     * check `MutableBufferCapacity` before writing.
     */
    RexxMutableBufferObject NewMutableBuffer(wholenumber_t a1) { return threadContext->NewMutableBuffer(a1); }
    /**
     * Answers 1 (true) where the object is an instance of `MutableBuffer` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsMutableBuffer(RexxObjectPtr a1) { return threadContext->IsMutableBuffer(a1); }
    /**
     * Answers the capacity of the `MutableBuffer`, the bytes it can hold without growing, or
     * 0 where the object is no `MutableBuffer`.
     */
    size_t MutableBufferCapacity(RexxMutableBufferObject a1) { return threadContext->MutableBufferCapacity(a1); }
    /**
     * Grows the `MutableBuffer`'s capacity to hold at least the size given, leaving it as it
     * is where it is already that large, and answers the address of its bytes afterwards, or
     * `NULL` where the object is no `MutableBuffer`. Where the room cannot be reserved the
     * capacity stays as it was and the address is still answered, so check
     * `MutableBufferCapacity` before writing.
     */
    POINTER SetMutableBufferCapacity(RexxMutableBufferObject a1, size_t a2) { return threadContext->SetMutableBufferCapacity(a1, a2); }
    /**
     * Answers the name of the variable the `VariableReference` stands for.
     */
    RexxStringObject VariableReferenceName(RexxVariableReferenceObject a1) { return threadContext->VariableReferenceName(a1); }
    /**
     * Answers the value of the variable the `VariableReference` stands for.
     */
    RexxObjectPtr VariableReferenceValue(RexxVariableReferenceObject a1) { return threadContext->VariableReferenceValue(a1); }
    /**
     * Assigns the object to the variable the `VariableReference` stands for.
     */
    void SetVariableReferenceValue(RexxVariableReferenceObject a1, RexxObjectPtr a2) { threadContext->SetVariableReferenceValue(a1, a2); }
    /**
     * Answers 1 (true) where the object is an instance of `VariableReference` itself, not of
     * a subclass, and 0 (false) otherwise.
     */
    logical_t IsVariableReference(RexxObjectPtr a1) { return threadContext->IsVariableReference(a1); }
    /**
     * Stores the object in the `StringTable` under the index the string gives, replacing any
     * item there. A null name is the null string. See r[native.threads.members].
     */
    void StringTablePut(RexxStringTableObject a1, RexxObjectPtr a2, CSTRING a3) { threadContext->StringTablePut(a1, a2, a3); }
    /**
     * Answers the item the `StringTable` holds under the index the string gives, or
     * `NULLOBJECT` where it holds none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableAt(RexxStringTableObject a1, CSTRING a2) { return threadContext->StringTableAt(a1, a2); }
    /**
     * Removes the entry under the index the string gives from the `StringTable` and answers
     * its item, or `NULLOBJECT` where there is none. A null name is the null string. See
     * r[native.threads.members].
     */
    RexxObjectPtr StringTableRemove(RexxStringTableObject a1, CSTRING a2) { return threadContext->StringTableRemove(a1, a2); }
    /**
     * Makes an empty `StringTable` and answers it.
     */
    RexxStringTableObject NewStringTable() { return threadContext->NewStringTable(); }
    /**
     * Answers 1 (true) where the object is an instance of `StringTable` itself, not of a
     * subclass, and 0 (false) otherwise.
     */
    logical_t IsStringTable(RexxObjectPtr a1) { return threadContext->IsStringTable(a1); }
    /**
     * Sends the message named by the string, in any case, to the object with the items of the
     * array as its arguments, an empty slot omitted, starting the method search at the scope
     * class as `~name:scope` does, and answers its result, or `NULLOBJECT` where there is none
     * or a condition was raised or thrown. A null name, or an argument array that is null or
     * not an `Array`, sends nothing and answers `NULLOBJECT`. See r[native.calls.send] and
     * r[native.calls.send.thrown].
     */
    RexxObjectPtr SendMessageScoped(RexxObjectPtr a1, CSTRING a2, RexxClassObject a3, RexxArrayObject a4) { return threadContext->SendMessageScoped(a1, a2, a3, a4); }
    /**
     * Answers the interpreter instance the thread context belongs to, the same for every
     * activity of that interpreter. See r[native.threads.instance].
     */
    RexxInstance *GetInterpreterInstance() { return threadContext->GetInterpreterInstance(); }
    /**
     * Raises the condition the condition object, a `Directory`, describes, at the calling
     * clause once the call returns, keeping the object's other entries in the condition object
     * it gets. A null handle or one the call does not hold raises 93.911, an object that is
     * not exactly a `Directory` raises 93.948, and one that describes no condition raises
     * 93.983. See r[native.calls.condition-object] and
     * r[native.calls.condition-object.checks].
     */
    void RaiseConditionObject(RexxDirectoryObject a1) { threadContext->RaiseConditionObject(a1); }
    /**
     * Throws the condition the condition object, a `Directory`, describes, as `Throw` does,
     * but returns: the routine goes on and the condition is thrown when it returns. An object
     * that fails the checks of `RaiseConditionObject` raises that error, not thrown. Available
     * from `THREAD_INTERFACE_VERSION_5_3_0`. See r[native.calls.throw-object].
     */
    void ThrowObject(RexxDirectoryObject a1) { threadContext->ThrowObject(a1); }
    /**
     * Answers the address the object's `CSELF` variable holds, a `Pointer`'s value or a
     * `Buffer`'s data, looking in the variables of the scope class and then of the scopes
     * after it in the object's class order, mixins included, and stopping at the first that
     * has a `CSELF` variable. Answers `NULL` where none has one, or the one found holds
     * neither.
     */
    POINTER ObjectToCSelf(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->ObjectToCSelf(a1, a2); }
    /**
     * Makes a Rexx whole number of the `wholenumber_t` value and answers it.
     */
    RexxObjectPtr WholeNumber(wholenumber_t a1) { return threadContext->WholeNumber(a1); }
    /**
     * Makes a Rexx whole number of the `uintptr_t` value and answers it.
     */
    RexxObjectPtr Uintptr(uintptr_t a1) { return threadContext->Uintptr(a1); }
    /**
     * Makes a Rexx whole number of the `intptr_t` value and answers it.
     */
    RexxObjectPtr Intptr(intptr_t a1) { return threadContext->Intptr(a1); }
    /**
     * Makes a Rexx whole number of the `stringsize_t` value and answers it.
     */
    RexxObjectPtr StringSize(size_t a1) { return threadContext->StringSize(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t WholeNumber(RexxObjectPtr a1, wholenumber_t *a2) { return threadContext->WholeNumber(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
     * else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
     * and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t StringSize(RexxObjectPtr a1, size_t *a2) { return threadContext->StringSize(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int64_t` value and answers it.
     */
    RexxObjectPtr Int64(int64_t a1) { return threadContext->Int64(a1); }
    /**
     * Makes a Rexx whole number of the `uint64_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt64(uint64_t a1) { return threadContext->UnsignedInt64(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int64(RexxObjectPtr a1, int64_t *a2) { return threadContext->Int64(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt64(RexxObjectPtr a1, uint64_t *a2) { return threadContext->UnsignedInt64(a1, a2); }
    /**
     * Makes a Rexx whole number of the `int32_t` value and answers it.
     */
    RexxObjectPtr Int32(int32_t a1) { return threadContext->Int32(a1); }
    /**
     * Makes a Rexx whole number of the `uint32_t` value and answers it.
     */
    RexxObjectPtr UnsignedInt32(uint32_t a1) { return threadContext->UnsignedInt32(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Int32(RexxObjectPtr a1, int32_t *a2) { return threadContext->Int32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t UnsignedInt32(RexxObjectPtr a1, uint32_t *a2) { return threadContext->UnsignedInt32(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
     * Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Uintptr(RexxObjectPtr a1, uintptr_t *a2) { return threadContext->Uintptr(a1, a2); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
     * the string value raises a condition, it answers 0 (false) and the condition stays held,
     * unlike `ObjectToValue`.
     */
    logical_t Intptr(RexxObjectPtr a1, intptr_t *a2) { return threadContext->Intptr(a1, a2); }
    /**
     * Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
     * is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
     * condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
     */
    logical_t Logical(RexxObjectPtr a1, logical_t *a2) { return threadContext->Logical(a1, a2); }
    /**
     * Answers `.true` for any value but 0, and `.false` for 0.
     */
    RexxObjectPtr Logical(logical_t a1) { return threadContext->Logical(a1); }
    /**
     * Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
     * value that is not a number becomes `nan`, `+infinity` or `-infinity`.
     */
    RexxObjectPtr Double(double a1) { return threadContext->Double(a1); }
    /**
     * Stores the object's value through the pointer and answers 1 (true) where its string
     * value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
     * (false). Where getting the string value raises a condition, it answers 0 (false) and the
     * condition stays held, unlike `ObjectToValue`.
     */
    logical_t Double(RexxObjectPtr a1, double *a2) { return threadContext->Double(a1, a2); }
    /**
     * Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
     * the same string, or `NULL` where getting the string value raises a condition. The
     * address stays valid until the call ends, or on an attached thread until it detaches or
     * releases the object's local reference.
     */
    CSTRING CString(RexxObjectPtr a1) { return threadContext->CString(a1); }
    /**
     * Makes a String of the given number of bytes copied from the address, NUL bytes
     * included. Answers `NULLOBJECT` where the address is null and the length is not 0.
     */
    RexxStringObject String(CSTRING a1, size_t a2) { return threadContext->String(a1, a2); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject String(CSTRING a1) { return threadContext->String(a1); }
    /**
     * Makes a String of the bytes before the NUL that ends the C string, or answers
     * `NULLOBJECT` for a null pointer.
     */
    RexxStringObject CString(CSTRING a1) { return threadContext->CString(a1); }
    /**
     * Makes an array that holds the object at index 1, or one empty place where the object
     * is `NULLOBJECT`.
     */
    RexxArrayObject Array(RexxObjectPtr a1) { return threadContext->Array(a1); }
    /**
     * Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2) { return threadContext->Array(a1, a2); }
    /**
     * Makes an array that holds the three objects at indexes 1 to 3, in order. A
     * `NULLOBJECT` leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3) { return threadContext->Array(a1, a2, a3); }
    /**
     * Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
     * leaves its place empty.
     */
    RexxArrayObject Array(RexxObjectPtr a1, RexxObjectPtr a2, RexxObjectPtr a3, RexxObjectPtr a4) { return threadContext->Array(a1, a2, a3, a4); }
    /**
     * The `.nil` object.
     */
    RexxObjectPtr Nil() { return threadContext->Nil(); }
    /**
     * The `.true` object, the string `1`.
     */
    RexxObjectPtr True() { return threadContext->True(); }
    /**
     * The `.false` object, the string `0`.
     */
    RexxObjectPtr False() { return threadContext->False(); }
    /**
     * The null string, the string of length 0.
     */
    RexxStringObject NullString() { return threadContext->NullString(); }
    /**
     * Answers the version of the interpreter, `REXX_CURRENT_INTERPRETER_VERSION`, in the
     * form `0x00xxyyzz`. See r[native.header.versions].
     */
    size_t InterpreterVersion() { return threadContext->InterpreterVersion(); }
    /**
     * Answers the language level the interpreter implements, `REXX_CURRENT_LANGUAGE_LEVEL`,
     * in the form `0x0000mmnn`. See r[native.header.versions].
     */
    size_t LanguageLevel() { return threadContext->LanguageLevel(); }
    /**
     * Makes the handler, of type `DIRECT_COMMAND_ENVIRONMENT` or
     * `REDIRECTING_COMMAND_ENVIRONMENT`, run the commands sent to the environment name, in any
     * case, in place of the one it had. Any other type, a null name or a null handler
     * registers nothing. See r[native.handlers.add].
     */
    void AddCommandEnvironment(const char *a1, REXXPFN a2, int a3) { threadContext->AddCommandEnvironment(a1, a2, a3); }
    /**
     * Adds the handler as `AddCommandEnvironment` does, but over the one in use under the
     * name, which `.CommandHandler~deregister` uncovers again. Answers `true` where it was
     * added, and `false` otherwise. See r[native.handlers.add].
     */
    logical_t StackCommandEnvironment(const char *a1, REXXPFN a2, int a3) { return threadContext->StackCommandEnvironment(a1, a2, a3); }
    /**
     * The pointer the `APPLICATION_DATA` option of `RexxCreateInterpreter`
     * gave the instance, or null where it gave none.
     */
    POINTER GetApplicationData() { return threadContext->GetApplicationData(); }
#endif
};

/**
 * `RexxIORedirectorContext_`.
 */
struct RexxIORedirectorContext_ {
    /**
     * The redirector context's interface table, set by the interpreter. Each C++
     * method of the context calls the member of the same name. See
     * r[native.header.context-methods].
     */
    IORedirectorInterface *functions;
#ifdef __cplusplus
    /**
     * Stores the address and length of the command's next input line through the two
     * pointers, or `NULL` and 0 past the last line or where input is not redirected. The
     * line is NUL-terminated and stays valid until the handler returns.
     */
    void ReadInput(CSTRING *a1, size_t *a2) { functions->ReadInput(this, a1, a2); }
    /**
     * Stores the address and length of one buffer holding every input line not yet read, each
     * ended by a line feed, or `NULL` and 0 where input is not redirected. Every call answers
     * the same NUL-terminated buffer, valid until the handler returns. It marks every line
     * read, so a later `ReadInput` reads nothing.
     */
    void ReadInputBuffer(CSTRING *a1, size_t *a2) { functions->ReadInputBuffer(this, a1, a2); }
    /**
     * Writes the bytes at the address, of the given length, as one line of the command's
     * output, whatever they hold. Does nothing where output is not redirected.
     */
    void WriteOutput(CSTRING a1, size_t a2) { functions->WriteOutput(this, a1, a2); }
    /**
     * Writes the bytes at the address, of the given length, as one line of the command's
     * error stream, among the output lines where both share a target. Does nothing where
     * error is not redirected.
     */
    void WriteError(CSTRING a1, size_t a2) { functions->WriteError(this, a1, a2); }
    /**
     * Writes the bytes to the command's output, ending a line at each line feed or carriage
     * return and line feed, even one split across two calls. A partial last line is continued
     * by the next `WriteOutputBuffer`, or ended as a line of its own by a `WriteOutput` or the
     * handler's return, when a lone carriage return left at its end is dropped. Does nothing
     * where output is not redirected.
     */
    void WriteOutputBuffer(CSTRING a1, size_t a2) { functions->WriteOutputBuffer(this, a1, a2); }
    /**
     * Writes the bytes to the command's error stream, split into lines as `WriteOutputBuffer`
     * splits them, a `WriteError` taking the place of `WriteOutput`, and among the output
     * lines where both share a target. Does nothing where error is not redirected.
     */
    void WriteErrorBuffer(CSTRING a1, size_t a2) { functions->WriteErrorBuffer(this, a1, a2); }
    /**
     * Answers 1 (true) where the command's input is redirected, so the read members read it,
     * else 0 (false).
     */
    logical_t IsInputRedirected() { return functions->IsInputRedirected(this); }
    /**
     * Answers 1 (true) where the command's output is redirected, so the output members write
     * to it, else 0 (false).
     */
    logical_t IsOutputRedirected() { return functions->IsOutputRedirected(this); }
    /**
     * Answers 1 (true) where the command's error stream is redirected, to its own target or
     * to the output's, else 0 (false).
     */
    logical_t IsErrorRedirected() { return functions->IsErrorRedirected(this); }
    /**
     * Answers 1 (true) where the command's output and error streams are redirected to one
     * target, so error lines go among the output lines in the order written, else 0 (false).
     */
    logical_t AreOutputAndErrorSameTarget() { return functions->AreOutputAndErrorSameTarget(this); }
    /**
     * Answers 1 (true) where the command was issued under an `ADDRESS ... WITH` redirection,
     * else 0 (false). Without one, the read members read nothing and the writes are dropped.
     */
    logical_t IsRedirectionRequested() { return functions->IsRedirectionRequested(this); }
#endif
};
/* END GENERATED context-structs */

/* BEGIN GENERATED constants */
/** @{ */
/**
 * The versions of each interface table. The name with no suffix, such as
 * `INSTANCE_INTERFACE_VERSION`, is the version of the table this interpreter
 * provides; a suffixed name is the version the table had in the interpreter
 * version the suffix names. See r[native.header.versions].
 */
#define INSTANCE_INTERFACE_VERSION_4_0_0 100
#define INSTANCE_INTERFACE_VERSION_5_0_0 101
#define INSTANCE_INTERFACE_VERSION_5_3_0 102
#define INSTANCE_INTERFACE_VERSION 102
#define THREAD_INTERFACE_VERSION_4_0_0 100
#define THREAD_INTERFACE_VERSION_4_1_1 101
#define THREAD_INTERFACE_VERSION_4_2_0 102
#define THREAD_INTERFACE_VERSION_5_0_0 103
#define THREAD_INTERFACE_VERSION_5_3_0 105
#define THREAD_INTERFACE_VERSION 105
#define METHOD_INTERFACE_VERSION_4_0_0 100
#define METHOD_INTERFACE_VERSION_4_2_0 101
#define METHOD_INTERFACE_VERSION_5_0_0 102
#define METHOD_INTERFACE_VERSION_5_3_0 103
#define METHOD_INTERFACE_VERSION 103
#define CALL_INTERFACE_VERSION_4_0_0 100
#define CALL_INTERFACE_VERSION_5_0_0 101
#define CALL_INTERFACE_VERSION_5_3_0 102
#define CALL_INTERFACE_VERSION 102
#define EXIT_INTERFACE_VERSION_4_0_0 100
#define EXIT_INTERFACE_VERSION_5_0_0 101
#define EXIT_INTERFACE_VERSION_5_3_0 102
#define EXIT_INTERFACE_VERSION 102
#define REDIRECT_INTERFACE_VERSION_5_0_0 100
#define REDIRECT_INTERFACE_VERSION 100
/** @} */
/** @{ */
/**
 * Interpreter versions, in the form `InterpreterVersion` answers: `0x00xxyyzz`
 * for version xx.yy.zz, each part a byte. `REXX_CURRENT_INTERPRETER_VERSION` is
 * this interpreter's. See r[native.header.versions].
 */
#define REXX_INTERPRETER_4_0_0 0x00040000
#define REXX_INTERPRETER_4_0_1 0x00040001
#define REXX_INTERPRETER_4_1_0 0x00040100
#define REXX_INTERPRETER_4_1_1 0x00040101
#define REXX_INTERPRETER_4_1_2 0x00040102
#define REXX_INTERPRETER_4_1_3 0x00040103
#define REXX_INTERPRETER_4_2_0 0x00040200
#define REXX_INTERPRETER_4_3_0 0x00040300
#define REXX_INTERPRETER_5_0_0 0x00050000
#define REXX_INTERPRETER_5_1_0 0x00050100
#define REXX_INTERPRETER_5_2_0 0x00050200
#define REXX_INTERPRETER_5_3_0 0x00050300
#define REXX_CURRENT_INTERPRETER_VERSION 0x00050300
/** @} */
/** @{ */
/**
 * Language levels, in the form `LanguageLevel` answers: `0x0000xxyy` for level
 * xx.yy, each part a byte. `REXX_CURRENT_LANGUAGE_LEVEL` is this interpreter's.
 * See r[native.header.versions].
 */
#define REXX_LANGUAGE_6_03 0x00000603
#define REXX_LANGUAGE_6_04 0x00000604
#define REXX_LANGUAGE_6_05 0x00000605
#define REXX_LANGUAGE_6_06 0x00000606
#define REXX_LANGUAGE_6_07 0x00000607
#define REXX_CURRENT_LANGUAGE_LEVEL 0x00000607
/** @} */

/** @{ */
/**
 * The value codes that name the type of a declaration's parameter or result, and
 * the type of a `ValueDescriptor`'s value in its `type`.
 * `REXX_OPTIONAL_ARGUMENT` is the bit that marks a parameter optional, and each
 * `REXX_VALUE_OPTIONAL_<name>` is the code `REXX_VALUE_<name>` with that bit
 * set. The five names with `__` before the type, such as `REXX_VALUE___int32_t`,
 * are second names of the codes without it, such as `REXX_VALUE_int32_t`. See
 * r[native.header.value-codes].
 */
#define REXX_OPTIONAL_ARGUMENT 0x8000
#define REXX_VALUE_ARGLIST 2
#define REXX_VALUE_NAME 3
#define REXX_VALUE_SCOPE 4
#define REXX_VALUE_CSELF 5
#define REXX_VALUE_OSELF 6
#define REXX_VALUE_SUPER 7
#define REXX_VALUE_RexxObjectPtr 11
#define REXX_VALUE_int 12
#define REXX_VALUE_wholenumber_t 13
#define REXX_VALUE_double 14
#define REXX_VALUE_CSTRING 15
#define REXX_VALUE_POINTER 16
#define REXX_VALUE_RexxStringObject 17
#define REXX_VALUE_stringsize_t 18
#define REXX_VALUE_float 19
#define REXX_VALUE_int8_t 20
#define REXX_VALUE_int16_t 21
#define REXX_VALUE_int32_t 22
#define REXX_VALUE_int64_t 23
#define REXX_VALUE_uint8_t 24
#define REXX_VALUE_uint16_t 25
#define REXX_VALUE_uint32_t 26
#define REXX_VALUE_uint64_t 27
#define REXX_VALUE_intptr_t 28
#define REXX_VALUE_uintptr_t 29
#define REXX_VALUE_logical_t 30
#define REXX_VALUE_RexxArrayObject 31
#define REXX_VALUE_RexxStemObject 32
#define REXX_VALUE_size_t 33
#define REXX_VALUE_ssize_t 34
#define REXX_VALUE_POINTERSTRING 35
#define REXX_VALUE_RexxClassObject 36
#define REXX_VALUE_RexxMutableBufferObject 37
#define REXX_VALUE_positive_wholenumber_t 38
#define REXX_VALUE_nonnegative_wholenumber_t 39
#define REXX_VALUE_RexxVariableReferenceObject 40
#define REXX_VALUE___int32_t 22
#define REXX_VALUE___int64_t 23
#define REXX_VALUE___uint32_t 26
#define REXX_VALUE___uint64_t 27
#define REXX_VALUE___uintptr_t 29
#define REXX_VALUE_OPTIONAL_RexxObjectPtr (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_RexxObjectPtr)
#define REXX_VALUE_OPTIONAL_int (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_int)
#define REXX_VALUE_OPTIONAL_wholenumber_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_wholenumber_t)
#define REXX_VALUE_OPTIONAL_double (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_double)
#define REXX_VALUE_OPTIONAL_CSTRING (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_CSTRING)
#define REXX_VALUE_OPTIONAL_POINTER (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_POINTER)
#define REXX_VALUE_OPTIONAL_RexxStringObject (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_RexxStringObject)
#define REXX_VALUE_OPTIONAL_stringsize_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_stringsize_t)
#define REXX_VALUE_OPTIONAL_float (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_float)
#define REXX_VALUE_OPTIONAL_int8_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_int8_t)
#define REXX_VALUE_OPTIONAL_int16_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_int16_t)
#define REXX_VALUE_OPTIONAL_int32_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_int32_t)
#define REXX_VALUE_OPTIONAL_int64_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_int64_t)
#define REXX_VALUE_OPTIONAL_uint8_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_uint8_t)
#define REXX_VALUE_OPTIONAL_uint16_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_uint16_t)
#define REXX_VALUE_OPTIONAL_uint32_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_uint32_t)
#define REXX_VALUE_OPTIONAL_uint64_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_uint64_t)
#define REXX_VALUE_OPTIONAL_intptr_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_intptr_t)
#define REXX_VALUE_OPTIONAL_uintptr_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_uintptr_t)
#define REXX_VALUE_OPTIONAL_logical_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_logical_t)
#define REXX_VALUE_OPTIONAL_RexxArrayObject (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_RexxArrayObject)
#define REXX_VALUE_OPTIONAL_RexxStemObject (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_RexxStemObject)
#define REXX_VALUE_OPTIONAL_size_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_size_t)
#define REXX_VALUE_OPTIONAL_ssize_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_ssize_t)
#define REXX_VALUE_OPTIONAL_POINTERSTRING (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_POINTERSTRING)
#define REXX_VALUE_OPTIONAL_RexxClassObject (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_RexxClassObject)
#define REXX_VALUE_OPTIONAL_RexxMutableBufferObject (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_RexxMutableBufferObject)
#define REXX_VALUE_OPTIONAL_positive_wholenumber_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_positive_wholenumber_t)
#define REXX_VALUE_OPTIONAL_nonnegative_wholenumber_t (REXX_OPTIONAL_ARGUMENT | REXX_VALUE_nonnegative_wholenumber_t)
/** @} */

/** @{ */
/**
 * The option names of the option list `RexxCreateInterpreter` takes.
 */
#define INITIAL_ADDRESS_ENVIRONMENT "InitialAddress"
#define APPLICATION_DATA "ApplicationData"
#define EXTERNAL_CALL_PATH "ExternalCallPath"
#define EXTERNAL_CALL_EXTENSIONS "ExternalCallPathExt"
#define REGISTERED_EXITS "RegisteredExits"
#define DIRECT_EXITS "DirectExits"
#define REGISTERED_ENVIRONMENTS "RegisteredEnvironments"
#define DIRECT_ENVIRONMENTS "DirectEnvironments"
#define REDIRECTING_ENVIRONMENTS "RedirectingEnvironments"
#define LOAD_REQUIRED_LIBRARY "LoadRequiredLibrary"
#define REGISTER_LIBRARY "RegisterLibrary"
/** @} */
/** @{ */
/**
 * The kinds of command handler `AddCommandEnvironment` and
 * `StackCommandEnvironment` take: one that only gets the command, or one that
 * can also read and write the command's redirected input and output.
 */
#define DIRECT_COMMAND_ENVIRONMENT 1
#define REDIRECTING_COMMAND_ENVIRONMENT 2
/** @} */

/** @{ */
/**
 * The constants of a package's entry tables and of an argument descriptor.
 * See r[native.header.entry-constants].
 */
#define REXX_ARGUMENT_TERMINATOR 0
#define ARGUMENT_EXISTS 0x01
#define SPECIAL_ARGUMENT 0x02
#define ROUTINE_TYPED_STYLE 1
#define ROUTINE_CLASSIC_STYLE 2
#define METHOD_TYPED_STYLE 1
#define REXX_PACKAGE_API_NO 20081030
/** @} */
/* END GENERATED constants */

/* BEGIN GENERATED argument-types */
/** @{ */
/**
 * `ARGUMENT_TYPE_<name>` is the C type of a parameter or result declared with
 * the value code `REXX_VALUE_<name>`, and `ARGUMENT_TYPE_OPTIONAL_<name>` the
 * same type for the optional form. See r[native.header.value-codes].
 */
#define ARGUMENT_TYPE_ARGLIST RexxArrayObject
#define ARGUMENT_TYPE_NAME CSTRING
#define ARGUMENT_TYPE_SCOPE RexxObjectPtr
#define ARGUMENT_TYPE_CSELF POINTER
#define ARGUMENT_TYPE_OSELF RexxObjectPtr
#define ARGUMENT_TYPE_SUPER RexxClassObject
#define ARGUMENT_TYPE_RexxObjectPtr RexxObjectPtr
#define ARGUMENT_TYPE_int int
#define ARGUMENT_TYPE_wholenumber_t wholenumber_t
#define ARGUMENT_TYPE_double double
#define ARGUMENT_TYPE_CSTRING CSTRING
#define ARGUMENT_TYPE_POINTER POINTER
#define ARGUMENT_TYPE_RexxStringObject RexxStringObject
#define ARGUMENT_TYPE_stringsize_t stringsize_t
#define ARGUMENT_TYPE_float float
#define ARGUMENT_TYPE_int8_t int8_t
#define ARGUMENT_TYPE_int16_t int16_t
#define ARGUMENT_TYPE_int32_t int32_t
#define ARGUMENT_TYPE_int64_t int64_t
#define ARGUMENT_TYPE___int32_t int32_t
#define ARGUMENT_TYPE___int64_t int64_t
#define ARGUMENT_TYPE_uint8_t uint8_t
#define ARGUMENT_TYPE_uint16_t uint16_t
#define ARGUMENT_TYPE_uint32_t uint32_t
#define ARGUMENT_TYPE_uint64_t uint64_t
#define ARGUMENT_TYPE___uint32_t uint32_t
#define ARGUMENT_TYPE___uint64_t uint64_t
#define ARGUMENT_TYPE_intptr_t intptr_t
#define ARGUMENT_TYPE_uintptr_t uintptr_t
#define ARGUMENT_TYPE___uintptr_t uintptr_t
#define ARGUMENT_TYPE_logical_t logical_t
#define ARGUMENT_TYPE_RexxArrayObject RexxArrayObject
#define ARGUMENT_TYPE_RexxStemObject RexxStemObject
#define ARGUMENT_TYPE_size_t size_t
#define ARGUMENT_TYPE_ssize_t ssize_t
#define ARGUMENT_TYPE_POINTERSTRING POINTER
#define ARGUMENT_TYPE_RexxClassObject RexxClassObject
#define ARGUMENT_TYPE_RexxMutableBufferObject RexxMutableBufferObject
#define ARGUMENT_TYPE_positive_wholenumber_t wholenumber_t
#define ARGUMENT_TYPE_nonnegative_wholenumber_t wholenumber_t
#define ARGUMENT_TYPE_RexxVariableReferenceObject RexxVariableReferenceObject
#define ARGUMENT_TYPE_OPTIONAL_RexxObjectPtr RexxObjectPtr
#define ARGUMENT_TYPE_OPTIONAL_int int
#define ARGUMENT_TYPE_OPTIONAL_wholenumber_t wholenumber_t
#define ARGUMENT_TYPE_OPTIONAL_double double
#define ARGUMENT_TYPE_OPTIONAL_CSTRING CSTRING
#define ARGUMENT_TYPE_OPTIONAL_POINTER POINTER
#define ARGUMENT_TYPE_OPTIONAL_RexxStringObject RexxStringObject
#define ARGUMENT_TYPE_OPTIONAL_stringsize_t stringsize_t
#define ARGUMENT_TYPE_OPTIONAL_float float
#define ARGUMENT_TYPE_OPTIONAL_int8_t int8_t
#define ARGUMENT_TYPE_OPTIONAL_int16_t int16_t
#define ARGUMENT_TYPE_OPTIONAL_int32_t int32_t
#define ARGUMENT_TYPE_OPTIONAL_int64_t int64_t
#define ARGUMENT_TYPE_OPTIONAL_uint8_t uint8_t
#define ARGUMENT_TYPE_OPTIONAL_uint16_t uint16_t
#define ARGUMENT_TYPE_OPTIONAL_uint32_t uint32_t
#define ARGUMENT_TYPE_OPTIONAL_uint64_t uint64_t
#define ARGUMENT_TYPE_OPTIONAL_intptr_t intptr_t
#define ARGUMENT_TYPE_OPTIONAL_uintptr_t uintptr_t
#define ARGUMENT_TYPE_OPTIONAL_logical_t logical_t
#define ARGUMENT_TYPE_OPTIONAL_RexxArrayObject RexxArrayObject
#define ARGUMENT_TYPE_OPTIONAL_RexxStemObject RexxStemObject
#define ARGUMENT_TYPE_OPTIONAL_size_t size_t
#define ARGUMENT_TYPE_OPTIONAL_ssize_t ssize_t
#define ARGUMENT_TYPE_OPTIONAL_POINTERSTRING POINTER
#define ARGUMENT_TYPE_OPTIONAL_RexxClassObject RexxClassObject
#define ARGUMENT_TYPE_OPTIONAL_RexxMutableBufferObject RexxMutableBufferObject
#define ARGUMENT_TYPE_OPTIONAL_positive_wholenumber_t wholenumber_t
#define ARGUMENT_TYPE_OPTIONAL_nonnegative_wholenumber_t wholenumber_t
#define ARGUMENT_TYPE_OPTIONAL_RexxVariableReferenceObject RexxVariableReferenceObject
/** @} */

/**
 * The type of a method's special parameter that is its receiver.
 * See r[native.header.special-types].
 */
typedef RexxObjectPtr OSELF;
/**
 * The type of a method's special parameter that is the address its receiver's
 * variable `CSELF` holds. See r[native.header.special-types].
 */
typedef POINTER CSELF;
/**
 * Another name of `POINTER`. No value code exists for it, so no declaration takes
 * a parameter of this type. See r[native.header.special-types].
 */
typedef POINTER BUFFER;
/**
 * The type of a special parameter that is the Array of the call's arguments.
 * See r[native.header.special-types].
 */
typedef RexxArrayObject ARGLIST;
/**
 * The type of a method's special parameter that is its scope.
 * See r[native.header.special-types].
 */
typedef RexxObjectPtr SCOPE;
/**
 * The type of a method's special parameter that is the class its scope
 * inherits from. See r[native.header.special-types].
 */
typedef RexxClassObject SUPER;
/**
 * The type of a special parameter that is the name the routine or method was
 * called by. See r[native.header.special-types].
 */
typedef CSTRING NAME;
/* END GENERATED argument-types */

/*
 * Declaring a library's routines and methods.
 *
 * RexxRoutineN(returnType, name, t1, n1, ..., tN, nN) begins the definition of
 * a routine of N parameters, for N from 0 to 10, and the function body that
 * follows the macro is the routine's code. Each tK is the name of a value code
 * (the part after REXX_VALUE_), and the parameter nK has the type
 * ARGUMENT_TYPE_tK; returnType names the value code of the result in the same
 * way. The body also sees the parameter context, the routine's call context.
 * RexxMethodN declares a method in the same way, whose context is a method
 * context.
 *
 * The macro defines two functions. name##_impl has the parameters the
 * declaration lists, after context, and the body. name is the entry the
 * routine table names: called with a null descriptor array it answers the
 * declaration's signature (the result's code, each parameter's code, then
 * REXX_ARGUMENT_TERMINATOR); called with an array, it calls name##_impl with
 * the values of elements 1 to N, stores the result in element 0 and answers a
 * null pointer. In C++ the entry has C linkage.
 *
 * The macros whose names begin with CORREXXT_ are this header's own and not
 * part of the interface.
 */

#ifdef __cplusplus
#define CORREXXT_C_LINKAGE extern "C"
#else
#define CORREXXT_C_LINKAGE
#endif

/* The items of a parenthesised list. */
#define CORREXXT_LIST(...) __VA_ARGS__

/* The value of descriptor i, as the type a parameter of code t has. */
#define CORREXXT_READ(t, i) ((ARGUMENT_TYPE_##t)arguments[i].value.value_##t)

/* The body's declaration, the entry, and the head of the body's definition,
 * for a declaration over the context type ctx whose result has the code rt.
 * codes, reads and params are parenthesised lists, each empty or starting
 * with a comma: the parameters' codes, the entry's reads of the descriptors,
 * and the body's parameters. */
#define CORREXXT_DECLARE(ctx, rt, name, codes, reads, params) \
    ARGUMENT_TYPE_##rt name##_impl(ctx *context CORREXXT_LIST params); \
    CORREXXT_C_LINKAGE uint16_t *RexxEntry name(ctx *context, ValueDescriptor *arguments) \
    { \
        static uint16_t types[] = {REXX_VALUE_##rt CORREXXT_LIST codes, REXX_ARGUMENT_TERMINATOR}; \
        if (arguments != NULL) \
        { \
            arguments[0].value.value_##rt = name##_impl(context CORREXXT_LIST reads); \
            return NULL; \
        } \
        return types; \
    } \
    ARGUMENT_TYPE_##rt name##_impl(ctx *context CORREXXT_LIST params)

/** @{ */
/**
 * RexxRoutineN(returnType, name, t1, n1, ..., tN, nN) begins the definition of
 * a routine of N parameters, and the function body that follows is its code.
 * Each tK names a value code (the part after `REXX_VALUE_`), and the parameter
 * nK has the type `ARGUMENT_TYPE_tK`; returnType names the result's value code
 * the same way. The body also sees `context`, the routine's call context.
 * See r[native.header.declaration].
 */
#define RexxRoutine0(returnType, name) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, (), (), ())
#define RexxRoutine1(returnType, name, t1, n1) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1), \
        (, CORREXXT_READ(t1, 1)), \
        (, ARGUMENT_TYPE_##t1 n1))
#define RexxRoutine2(returnType, name, t1, n1, t2, n2) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2))
#define RexxRoutine3(returnType, name, t1, n1, t2, n2, t3, n3) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3))
#define RexxRoutine4(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4))
#define RexxRoutine5(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5))
#define RexxRoutine6(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6))
#define RexxRoutine7(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7))
#define RexxRoutine8(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7, t8, n8) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7, REXX_VALUE_##t8), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7), CORREXXT_READ(t8, 8)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7, ARGUMENT_TYPE_##t8 n8))
#define RexxRoutine9(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7, t8, n8, t9, n9) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7, REXX_VALUE_##t8, REXX_VALUE_##t9), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7), CORREXXT_READ(t8, 8), CORREXXT_READ(t9, 9)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7, ARGUMENT_TYPE_##t8 n8, ARGUMENT_TYPE_##t9 n9))
#define RexxRoutine10(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7, t8, n8, t9, n9, t10, n10) \
    CORREXXT_DECLARE(RexxCallContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7, REXX_VALUE_##t8, REXX_VALUE_##t9, REXX_VALUE_##t10), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7), CORREXXT_READ(t8, 8), CORREXXT_READ(t9, 9), CORREXXT_READ(t10, 10)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7, ARGUMENT_TYPE_##t8 n8, ARGUMENT_TYPE_##t9 n9, ARGUMENT_TYPE_##t10 n10))

/** @} */

/** @{ */
/**
 * RexxMethodN(returnType, name, t1, n1, ..., tN, nN) begins the definition of a
 * method of N parameters, as RexxRoutineN does for a routine; the body sees
 * `context`, the method context. See r[native.header.declaration].
 */
#define RexxMethod0(returnType, name) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, (), (), ())
#define RexxMethod1(returnType, name, t1, n1) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1), \
        (, CORREXXT_READ(t1, 1)), \
        (, ARGUMENT_TYPE_##t1 n1))
#define RexxMethod2(returnType, name, t1, n1, t2, n2) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2))
#define RexxMethod3(returnType, name, t1, n1, t2, n2, t3, n3) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3))
#define RexxMethod4(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4))
#define RexxMethod5(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5))
#define RexxMethod6(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6))
#define RexxMethod7(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7))
#define RexxMethod8(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7, t8, n8) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7, REXX_VALUE_##t8), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7), CORREXXT_READ(t8, 8)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7, ARGUMENT_TYPE_##t8 n8))
#define RexxMethod9(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7, t8, n8, t9, n9) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7, REXX_VALUE_##t8, REXX_VALUE_##t9), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7), CORREXXT_READ(t8, 8), CORREXXT_READ(t9, 9)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7, ARGUMENT_TYPE_##t8 n8, ARGUMENT_TYPE_##t9 n9))
#define RexxMethod10(returnType, name, t1, n1, t2, n2, t3, n3, t4, n4, t5, n5, t6, n6, t7, n7, t8, n8, t9, n9, t10, n10) \
    CORREXXT_DECLARE(RexxMethodContext, returnType, name, \
        (, REXX_VALUE_##t1, REXX_VALUE_##t2, REXX_VALUE_##t3, REXX_VALUE_##t4, REXX_VALUE_##t5, REXX_VALUE_##t6, REXX_VALUE_##t7, REXX_VALUE_##t8, REXX_VALUE_##t9, REXX_VALUE_##t10), \
        (, CORREXXT_READ(t1, 1), CORREXXT_READ(t2, 2), CORREXXT_READ(t3, 3), CORREXXT_READ(t4, 4), CORREXXT_READ(t5, 5), CORREXXT_READ(t6, 6), CORREXXT_READ(t7, 7), CORREXXT_READ(t8, 8), CORREXXT_READ(t9, 9), CORREXXT_READ(t10, 10)), \
        (, ARGUMENT_TYPE_##t1 n1, ARGUMENT_TYPE_##t2 n2, ARGUMENT_TYPE_##t3 n3, ARGUMENT_TYPE_##t4 n4, ARGUMENT_TYPE_##t5 n5, ARGUMENT_TYPE_##t6 n6, ARGUMENT_TYPE_##t7 n7, ARGUMENT_TYPE_##t8 n8, ARGUMENT_TYPE_##t9 n9, ARGUMENT_TYPE_##t10 n10))

/** @} */

/** @{ */
/**
 * Declarations of the entries a routine or method declaration defines, for a
 * table in another source file than the declaration, and of a classic
 * function. The first two end in a semicolon, so a use may omit its own.
 */
#define REXX_TYPED_ROUTINE_PROTOTYPE(name) \
    CORREXXT_C_LINKAGE uint16_t *RexxEntry name(RexxCallContext *context, ValueDescriptor *arguments);
#define REXX_METHOD_PROTOTYPE(name) \
    CORREXXT_C_LINKAGE uint16_t *RexxEntry name(RexxMethodContext *context, ValueDescriptor *arguments);
#define REXX_CLASSIC_ROUTINE_PROTOTYPE(name) RexxRoutineHandler name

/** @} */

/** @{ */
/**
 * The rows of a routine table and of a method table: the style, the name the
 * row is found by (n, as written) and the entry e. A table ends with the row
 * REXX_LAST_ROUTINE() or REXX_LAST_METHOD(), whose fields are all zero.
 * See r[native.header.tables].
 */
#define REXX_ROUTINE(s, n, e) {s, 0, #n, (void *)e, 0, 0}
#define REXX_TYPED_ROUTINE(n, e) {ROUTINE_TYPED_STYLE, 0, #n, (void *)e, 0, 0}
#define REXX_CLASSIC_ROUTINE(n, e) {ROUTINE_CLASSIC_STYLE, 0, #n, (void *)e, 0, 0}
#define REXX_LAST_ROUTINE() {0, 0, NULL, NULL, 0, 0}
#define REXX_METHOD_ENTRY(n, e) {METHOD_TYPED_STYLE, 0, #n, (void *)e, 0, 0}
#define REXX_METHOD(n, e) {METHOD_TYPED_STYLE, 0, #n, (void *)e, 0, 0}
#define REXX_LAST_METHOD() {0, 0, NULL, NULL, 0, 0}

/** @} */

/** @{ */
/**
 * The first two fields of a package entry, each followed by a comma, and the
 * package version of a package that gives none. See r[native.header.package].
 */
#define STANDARD_PACKAGE_HEADER sizeof(RexxPackageEntry), REXX_PACKAGE_API_NO,
#define NO_VERSION_YET NULL

/** @} */

/**
 * Defines RexxGetPackage, the function the interpreter looks up in a library
 * and which answers the address of the package entry `name##_package_entry`.
 */
#define OOREXX_GET_PACKAGE(name) \
    BEGIN_EXTERN_C() \
    REXXEXPORT RexxPackageEntry *RexxEntry RexxGetPackage(void) { return &name##_package_entry; } \
    END_EXTERN_C()

/** @{ */
/**
 * The parts of a signature word: its value code without the optional bit, and
 * whether the optional bit is set. See r[native.header.value-codes].
 */
#define ARGUMENT_TYPE(t) ((t) & ~REXX_OPTIONAL_ARGUMENT)
#define IS_OPTIONAL_ARGUMENT(t) (((t) & REXX_OPTIONAL_ARGUMENT) != 0)

/** @} */

/** @{ */
/**
 * The value a descriptor v holds as the value code t, and the assignment of
 * val to it as that code, which sets its type and leaves its flags.
 * See r[native.header.descriptors].
 */
#define GET_REXX_VALUE(v, t) ((v).value.value_##t)
#define SET_REXX_VALUE(v, t, val) ((v).type = REXX_VALUE_##t, (v).value.value_##t = (val))

/** @} */

/** @{ */
/**
 * In the code of a routine or method, whether its argument i (from 1, counted
 * over the declaration's parameters) was given, and whether it was omitted.
 * They read the context, so only C++ code can use them.
 * See r[native.header.argument-exists].
 */
#define argumentExists(i) ((context->arguments[i].flags & ARGUMENT_EXISTS) != 0)
#define argumentOmitted(i) (!argumentExists(i))
/** @} */

/* BEGIN GENERATED exports */
/**
 * Creates an interpreter instance and attaches the calling thread to it, writing the
 * instance and the thread's context through the first two pointers where they are not
 * `NULL`. The option list, which may be `NULL`, ends at an entry whose name is `NULL`,
 * and an entry of an unknown name ends it too. Answers 1 on success and 0 where the
 * interpreter did not start.
 */
RexxReturnCode REXXENTRY RexxCreateInterpreter(RexxInstance **, RexxThreadContext **, RexxOption *);
/* END GENERATED exports */

#ifdef __cplusplus
}
#endif

#endif
