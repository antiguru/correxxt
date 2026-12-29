#include <string.h>
#include "oorexxapi.h"

static RexxThreadContext *kept;
static RexxObjectPtr stashed;

// Releases one string twice, then answers it.
RexxRoutine0(RexxObjectPtr, RelTwice)
{
    RexxObjectPtr s = context->String("released twice");
    context->ReleaseLocalReference(s);
    context->ReleaseLocalReference(s);
    return s;
}

// Keeps a string's handle and this call's thread context for a later call.
RexxRoutine0(RexxObjectPtr, RelStash)
{
    kept = context->threadContext;
    stashed = context->String("stashed");
    return context->String("kept");
}

// Releases the handle an earlier call kept, through that call's context,
// which this call never held.
RexxRoutine0(RexxObjectPtr, RelStale)
{
    kept->ReleaseLocalReference(stashed);
    return context->String("stale released");
}

// Releases one string of two and makes and releases n more; answers the
// other, then the released one's length.
RexxRoutine1(RexxObjectPtr, RelOne, int, n)
{
    RexxObjectPtr gone = context->String("released among many");
    RexxObjectPtr held = context->String("held among many");
    context->ReleaseLocalReference(gone);
    for (int i = 0; i < n; i++) {
        context->ReleaseLocalReference(context->String("some string that is long enough to be boxed on the heap"));
    }
    return held;
}

// Answers the length of a string read after its release.
RexxRoutine0(size_t, RelLength)
{
    RexxStringObject s = context->String("read after release");
    context->ReleaseLocalReference(s);
    return context->StringLength(s);
}

// Writes a buffer string's bytes through the address `BufferStringData`
// answered, releases the string, and finishes it: the writable area the call
// made for it lasts until the call returns, so the finished string holds what
// was written.
RexxRoutine0(RexxObjectPtr, RelBuffer)
{
    RexxBufferStringObject buffer = context->NewBufferString(5);
    POINTER data = context->BufferStringData(buffer);
    memcpy(data, "bytes", 5);
    context->ReleaseLocalReference(buffer);
    return context->FinishBufferString(buffer, 5);
}

// Reads a string through the addresses `StringData` and `ObjectToStringValue` answered for it after
// its release, once a collection may have freed it and later strings of the same length have
// been read the same way, and answers what each address held.
RexxRoutine0(RexxObjectPtr, RelData)
{
    RexxStringObject first = context->String("the first string, read after its release");
    CSTRING data = context->StringData(first);
    CSTRING value = context->ObjectToStringValue(first);
    context->ReleaseLocalReference(first);
    for (int i = 0; i < 50; i++) {
        RexxStringObject later = context->String("a later string, of the length of the first");
        context->StringData(later);
        context->ReleaseLocalReference(later);
    }
    char both[200];
    strcpy(both, data);
    strcat(both, " / ");
    strcat(both, value);
    return context->String(both);
}

RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(RelTwice, RelTwice),
    REXX_TYPED_ROUTINE(RelStash, RelStash),
    REXX_TYPED_ROUTINE(RelStale, RelStale),
    REXX_TYPED_ROUTINE(RelOne, RelOne),
    REXX_TYPED_ROUTINE(RelLength, RelLength),
    REXX_TYPED_ROUTINE(RelBuffer, RelBuffer),
    REXX_TYPED_ROUTINE(RelData, RelData),
    REXX_LAST_ROUTINE()
};
RexxPackageEntry relsem_package_entry = {
    STANDARD_PACKAGE_HEADER
    REXX_INTERPRETER_4_0_0,
    "relsem", "1.0.0", NULL, NULL, routines, NULL
};
OOREXX_GET_PACKAGE(relsem);
