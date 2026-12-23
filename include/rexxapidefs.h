/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/**
 * @file
 * The codes of the classic Rexx programming interface: how a program is
 * called, the exit function and subfunction codes, the shared-variable
 * request and answer codes, and the flags and return codes of registration,
 * the macrospace and the queues.
 */

/*
 * The section between the BEGIN GENERATED and END GENERATED lines is written
 * from correxxt's Rust definitions by src/api/src/header.rs:
 * change those, then run the headers_are_current test of correxxt-api with
 * REXX_HEADERS_REFRESH=1.
 */

#ifndef CORREXXT_REXXAPIDEFS_H
#define CORREXXT_REXXAPIDEFS_H

/* BEGIN GENERATED constants */
/** @{ */
/**
 * How `RexxStart` runs the program it is given: as a command, a subroutine, a
 * function, a method or a script. See r[native.header.classic-start].
 */
#define RXCOMMAND 0
#define RXSUBROUTINE 1
#define RXFUNCTION 2
#define RXMETHOD 3
#define RXSCRIPT 4
/** @} */
/** @{ */
/**
 * The exit codes of a `RXSYSEXIT` list or a `RexxContextExit` list, each of
 * which ends at an entry of `RXENDLST`. `RXNOOFEXITS` is one more than the
 * highest exit code.
 */
#define RXENDLST 0
#define RXFNC 2
#define RXCMD 3
#define RXMSQ 4
#define RXSIO 5
#define RXHLT 7
#define RXTRC 8
#define RXINI 9
#define RXTER 10
#define RXEXF 12
#define RXNOVAL 13
#define RXVALUE 14
#define RXOFNC 15
#define RXNOOFEXITS 16
/** @} */
/** @{ */
/**
 * The subfunction codes an exit handler receives with its exit code, which say
 * what the interpreter asks of it.
 */
#define RXFNCCAL 1
#define RXCMDHST 1
#define RXMSQPLL 1
#define RXMSQPSH 2
#define RXMSQSIZ 3
#define RXMSQNAM 20
#define RXSIOSAY 1
#define RXSIOTRC 2
#define RXSIOTRD 3
#define RXSIODTR 4
#define RXSIOTLL 5
#define RXHLTCLR 1
#define RXHLTTST 2
#define RXTRCTST 1
#define RXINIEXT 1
#define RXTEREXT 1
#define RXEXFCAL 1
#define RXNOVALCALL 1
#define RXVALUECALL 1
#define RXOFNCCAL 1
/** @} */
/** @{ */
/**
 * What an exit handler answers: it handled the request, it leaves the request
 * to the interpreter, or it reports an error in handling it.
 * See r[native.header.classic-handlers].
 */
#define RXEXIT_HANDLED 0
#define RXEXIT_NOT_HANDLED 1
#define RXEXIT_RAISE_ERROR (-1)
/** @} */
/** @{ */
/**
 * The function codes a `SHVBLOCK` gives `RexxVariablePool` in `shvcode`, and the
 * bits the pool sets in each block's `shvret`. The pool answers every block's
 * `shvret` OR'ed together, or `RXSHV_NOAVL` where the calling thread runs no
 * external function, subcommand handler or exit. Some function codes and return
 * codes share a value.
 */
#define RXSHV_OK 0x00
#define RXSHV_SET 0x00
#define RXSHV_FETCH 0x01
#define RXSHV_NEWV 0x01
#define RXSHV_DROPV 0x02
#define RXSHV_LVAR 0x02
#define RXSHV_SYSET 0x03
#define RXSHV_SYFET 0x04
#define RXSHV_TRUNC 0x04
#define RXSHV_SYDRO 0x05
#define RXSHV_NEXTV 0x06
#define RXSHV_PRIV 0x07
#define RXSHV_BADN 0x08
#define RXSHV_MEMFL 0x10
#define RXSHV_BADF 0x80
#define RXSHV_NOAVL 144
/** @} */
/** @{ */
/**
 * The flags and return codes of the subcommand registration, drop and query
 * calls, and `RXSUBCOM_ISREG`, which a query writes to its flag word.
 * `RXSUBCOM_ERROR` and `RXSUBCOM_FAILURE` are the bits a subcommand handler sets
 * in its flags to report an error or a failure. See
 * r[native.header.classic-handlers].
 */
#define RXSUBCOM_DROPPABLE 0x00
#define RXSUBCOM_OK 0
#define RXSUBCOM_ERROR 0x01
#define RXSUBCOM_ISREG 0x01
#define RXSUBCOM_NONDROP 0x01
#define RXSUBCOM_FAILURE 0x02
#define RXSUBCOM_DUP 10
#define RXSUBCOM_MAXREG 20
#define RXSUBCOM_NOTREG 30
#define RXSUBCOM_NOCANDROP 40
#define RXSUBCOM_LOADERR 50
#define RXSUBCOM_NOPROC 127
#define RXSUBCOM_BADENTRY 1001
#define RXSUBCOM_NOEMEM 1002
#define RXSUBCOM_BADTYPE 1003
#define RXSUBCOM_NOTINIT 1004
/** @} */
/** @{ */
/**
 * The flags and return codes of the exit registration, drop and query calls, and
 * `RXEXIT_ISREG`, which a query writes to its flag word. Nothing reads
 * `RXEXIT_ERROR` or `RXEXIT_FAILURE`: an `RXCMD` exit reports an error or a
 * failure through `rxfcerr` and `rxfcfail`. See r[native.header.exit-flags].
 */
#define RXEXIT_DROPPABLE 0x00
#define RXEXIT_OK 0
#define RXEXIT_ERROR 0x01
#define RXEXIT_ISREG 0x01
#define RXEXIT_NONDROP 0x01
#define RXEXIT_FAILURE 0x02
#define RXEXIT_DUP 10
#define RXEXIT_MAXREG 20
#define RXEXIT_NOTREG 30
#define RXEXIT_NOCANDROP 40
#define RXEXIT_LOADERR 50
#define RXEXIT_NOPROC 127
#define RXEXIT_BADENTRY 1001
#define RXEXIT_NOEMEM 1002
#define RXEXIT_BADTYPE 1003
#define RXEXIT_NOTINIT 1004
/** @} */
/** @{ */
/**
 * The kinds and return codes of the external function registration, drop and
 * query calls. See r[native.header.classic-functions].
 */
#define RXFUNC_OK 0
#define RXFUNC_DYNALINK 1
#define RXFUNC_CALLENTRY 2
#define RXFUNC_DEFINED 10
#define RXFUNC_NOMEM 20
#define RXFUNC_NOTREG 30
#define RXFUNC_MODNOTFND 40
#define RXFUNC_ENTNOTFND 50
#define RXFUNC_BADTYPE 70
#define RXFUNC_NOEMEM 1002
#define RXFUNC_NOTINIT 1004
/** @} */
/** @{ */
/**
 * The search positions and return codes of the macrospace calls.
 * See r[native.header.classic-macros].
 */
#define RXMACRO_OK 0
#define RXMACRO_NO_STORAGE 1
#define RXMACRO_SEARCH_BEFORE 1
#define RXMACRO_NOT_FOUND 2
#define RXMACRO_SEARCH_AFTER 2
#define RXMACRO_EXTENSION_REQUIRED 3
#define RXMACRO_ALREADY_EXISTS 4
#define RXMACRO_FILE_ERROR 5
#define RXMACRO_SIGNATURE_ERROR 6
#define RXMACRO_SOURCE_NOT_FOUND 7
#define RXMACRO_INVALID_POSITION 8
#define RXMACRO_NOT_INIT 1004
/** @} */
/** @{ */
/**
 * The flags and return codes of the queue calls.
 * See r[native.header.classic-queues].
 */
#define RXQUEUE_FIFO 0
#define RXQUEUE_NOWAIT 0
#define RXQUEUE_OK 0
#define RXQUEUE_LIFO 1
#define RXQUEUE_STORAGE 1
#define RXQUEUE_WAIT 1
#define RXQUEUE_SIZE 2
#define RXQUEUE_DUP 3
#define RXQUEUE_BADQNAME 5
#define RXQUEUE_PRIORITY 6
#define RXQUEUE_BADWAITFLAG 7
#define RXQUEUE_EMPTY 8
#define RXQUEUE_NOTREG 9
#define RXQUEUE_ACCESS 10
#define RXQUEUE_MAXREG 11
#define RXQUEUE_MEMFAIL 1002
#define RXQUEUE_NOEMEM 1002
#define RXQUEUE_NOTINIT 1004
/** @} */
/** @{ */
/**
 * The return codes of a call that uses the API service.
 * See r[native.header.classic-service].
 */
#define RXAPI_OK 0
#define RXAPI_MEMFAIL 1002
#define RXAPI_NORXAPI 1004
/** @} */
/** @{ */
/**
 * The return codes of `RexxSetHalt`, `RexxSetTrace` and `RexxResetTrace`, which
 * answer `RXARI_OK` or `RXARI_NOT_FOUND`; none of them answers
 * `RXARI_PROCESSING_ERROR`.
 */
#define RXARI_OK 0
#define RXARI_NOT_FOUND 1
#define RXARI_PROCESSING_ERROR 2
/** @} */
/** @{ */
/**
 * The size in bytes of the result buffer handed to an external function and to a
 * subcommand handler, and of the `retc` buffer of the function and command
 * exits. See r[native.header.classic-start].
 */
#define RXAUTOBUFLEN 256
/** @} */
/* END GENERATED constants */

#endif
