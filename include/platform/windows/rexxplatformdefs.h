/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/**
 * @file
 * The calling conventions of the Rexx programming interface on this platform.
 */

/*
 * The section between the BEGIN GENERATED and END GENERATED lines is written
 * from the per-platform table of src/api/src/header.rs:
 * change that, then run the headers_are_current test of correxxt-api with
 * REXX_HEADERS_REFRESH=1.
 */

#ifndef CORREXXT_REXXPLATFORMDEFS_H
#define CORREXXT_REXXPLATFORMDEFS_H

/* BEGIN GENERATED platform-defs */
/**
 * The calling convention of every function the interpreter calls or exports.
 * See r[native.header.platform].
 */
#define REXXENTRY APIENTRY
/**
 * Marks a function that a library exports by name.
 * See r[native.header.platform].
 */
#define REXXEXPORT __declspec(dllexport)
/* END GENERATED platform-defs */

/**
 * A 64-bit integer constant of the given value, where the compiler's headers
 * give no such macro.
 */
#ifndef __INT64_C
#define __INT64_C(value) value##LL
#endif

#endif
