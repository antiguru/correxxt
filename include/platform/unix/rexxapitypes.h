/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/**
 * @file
 * The types of the Rexx programming interface whose definition is this
 * platform's.
 */

/*
 * The section between the BEGIN GENERATED and END GENERATED lines is written
 * from the per-platform table of src/api/src/header.rs:
 * change that, then run the headers_are_current test of correxxt-api with
 * REXX_HEADERS_REFRESH=1. The rest of this file is written by hand.
 */

#ifndef CORREXXT_REXXAPITYPES_H
#define CORREXXT_REXXAPITYPES_H

/**
 * Asks a C++ library older than C++11 for the limits of the fixed-width
 * types, which __REXX64__ below reads.
 */
#ifndef __STDC_LIMIT_MACROS
#define __STDC_LIMIT_MACROS
#endif

/* BEGIN GENERATED platform-types */
#include <stdlib.h>
#include <stddef.h>
#include <stdint.h>
#include <limits.h>
#include <unistd.h>
#include <sys/types.h>
#include <pthread.h>

/**
 * The type of an entry point that the classic registration functions take.
 * See r[native.header.platform].
 */
typedef void *REXXPFN;
/**
 * The identifier of a process, as `RexxSetHalt`, `RexxSetTrace` and
 * `RexxResetTrace` take it. See r[native.header.platform].
 */
typedef pid_t process_id_t;
/**
 * The identifier of a thread, as `RexxSetHalt`, `RexxSetTrace` and
 * `RexxResetTrace` take it. See r[native.header.platform].
 */
typedef pthread_t thread_id_t;

/**
 * The struct `_REXXDATETIME` by its type name; see its definition.
 */
typedef struct _REXXDATETIME REXXDATETIME;

/**
 * The Unix timestamp returned by the classic queue pull.
 * See r[native.header.queue-time].
 */
struct _REXXDATETIME {
    /**
     * The hour the item was queued, 0 to 23, in the API service's local time.
     * `RexxPullQueue` sets it.
     */
    uint16_t hours;
    /**
     * The minute the item was queued, 0 to 59. `RexxPullQueue` sets it.
     */
    uint16_t minutes;
    /**
     * The second the item was queued. `RexxPullQueue` sets it.
     */
    uint16_t seconds;
    /**
     * The fraction of the second in hundredths, which `RexxPullQueue` sets to 0. See
     * r[native.header.queue-time].
     */
    uint16_t hundredths;
    /**
     * The day of the month the item was queued, 1 to 31. `RexxPullQueue` sets it.
     */
    uint16_t day;
    /**
     * The month the item was queued, counted from 0 for January. `RexxPullQueue` sets
     * it.
     */
    uint16_t month;
    /**
     * The year the item was queued, counted from 1900. `RexxPullQueue` sets it.
     */
    uint16_t year;
    /**
     * The day of the week the item was queued, counted from 0 for Sunday.
     * `RexxPullQueue` sets it.
     */
    uint16_t weekday;
    /**
     * The fraction of the second in microseconds, which `RexxPullQueue` sets to 0.
     */
    size_t microseconds;
    /**
     * The day of the year the item was queued, counted from 0. `RexxPullQueue` sets
     * it.
     */
    size_t yearday;
    /**
     * `RexxPullQueue` sets it to 1 with the other fields when it hands back an item; a pull
     * that hands back none leaves the struct as it was.
     */
    uint16_t valid;
};
/* END GENERATED platform-types */

/**
 * Defined where a pointer has 64 bits. See r[native.header.platform].
 */
#if UINTPTR_MAX > 0xffffffffu
#define __REXX64__
#endif

/**
 * The least value of ssize_t. See r[native.header.platform].
 */
#ifndef SSIZE_MIN
#define SSIZE_MIN (-SSIZE_MAX - 1)
#endif

#endif
