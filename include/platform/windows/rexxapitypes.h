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

/* BEGIN GENERATED platform-types */
#include <stddef.h>
#include <stdint.h>
#include <limits.h>
#include <windows.h>

/**
 * A signed size, as wide as `size_t`.
 */
typedef SSIZE_T ssize_t;
/**
 * The identifier of a process, as `RexxSetHalt`, `RexxSetTrace` and
 * `RexxResetTrace` take it. See r[native.header.platform].
 */
typedef DWORD process_id_t;
/**
 * The identifier of a thread, as `RexxSetHalt`, `RexxSetTrace` and
 * `RexxResetTrace` take it. See r[native.header.platform].
 */
typedef DWORD thread_id_t;
/* END GENERATED platform-types */

/**
 * Defined where a pointer has 64 bits. See r[native.header.platform].
 */
#if defined(_WIN64)
#define __REXX64__
#endif
/**
 * The greatest value of ssize_t, where the compiler's headers give none.
 */
#ifndef SSIZE_MAX
#define SSIZE_MAX ((ssize_t)(SIZE_MAX >> 1))
#endif
/**
 * The least value of ssize_t. See r[native.header.platform].
 */
#ifndef SSIZE_MIN
#define SSIZE_MIN (-SSIZE_MAX - 1)
#endif

/**
 * The type of an entry point that the classic registration functions take.
 * See r[native.header.platform].
 */
typedef size_t (APIENTRY *REXXPFN)();

#endif
