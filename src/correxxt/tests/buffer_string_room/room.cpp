// A buffer string of a length there is no room for: `RoomFor(power)` asks for 2 to the `power`
// bytes, for a power below the width of `size_t`, or for SIZE_MAX where `power` is 64, and
// answers whether the string came back and whether a condition is pending, which raises as the
// routine returns.
#include <stdint.h>
#include <stdio.h>
#include "oorexxapi.h"

RexxRoutine1(RexxObjectPtr, RoomFor, int, power)
{
    RexxThreadContext *thread = context->threadContext;
    size_t length = power >= 64 ? SIZE_MAX : (size_t)1 << power;
    RexxBufferStringObject string = thread->NewBufferString(length);
    char answer[64];
    snprintf(answer, sizeof answer, "%s, pending %d", string ? "made" : "null",
             (int)thread->CheckCondition());
    return thread->String(answer);
}

RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(RoomFor, RoomFor),
    REXX_LAST_ROUTINE(),
};

RexxPackageEntry room_package_entry = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "room", "1.0.0", NULL, NULL, routines, NULL,
};

OOREXX_GET_PACKAGE(room);
