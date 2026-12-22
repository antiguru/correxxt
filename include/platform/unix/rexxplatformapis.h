/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/**
 * @file
 * The exported functions of the Rexx programming interface whose signatures
 * name a type of this platform's. rexx.h includes this file once it has
 * declared the types the signatures name.
 */

/*
 * The section between the BEGIN GENERATED and END GENERATED lines is written
 * from correxxt's Rust definitions by src/api/src/header.rs:
 * change those, then run the headers_are_current test of correxxt-api with
 * REXX_HEADERS_REFRESH=1.
 */

#ifndef CORREXXT_REXXPLATFORMAPIS_H
#define CORREXXT_REXXPLATFORMAPIS_H

#ifdef __cplusplus
extern "C" {
#endif

/* BEGIN GENERATED platform-exports */
/**
 * Takes the first line of a queue as `RexxPullFromQueue` does, and writes the time it was
 * added in this platform's date and time type: on Unix a `REXXDATETIME` whose `valid` is 1 and
 * whose `hundredths` and `microseconds` are 0, on Windows a `SYSTEMTIME` whose `wMilliseconds`
 * is 0. A `REXXDATETIME` counts the month from 0 and the year from 1900, as
 * `RexxPullFromQueue` does; a `SYSTEMTIME` counts the month from 1 and holds the whole year.
 */
RexxReturnCode REXXENTRY RexxPullQueue(CSTRING, RXSTRING *, REXXDATETIME *, size_t);

/**
 * A pointer to a function of `RexxPullQueue`'s type.
 */
typedef RexxReturnCode (REXXENTRY *PFNREXXPULLQUEUE)(CSTRING, RXSTRING *, REXXDATETIME *, size_t);
/* END GENERATED platform-exports */

#ifdef __cplusplus
}
#endif

#endif
