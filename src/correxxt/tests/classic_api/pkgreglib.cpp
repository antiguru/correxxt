// A library with a package entry whose routine table has typed and classic rows, some under a
// name that differs from the exported function, beside exported classic handlers the table
// does not list, one of them named in the capitals of a typed row's function. Built as
// `libpkgreglib` for the `pkgreg` driver.
#include <stdio.h>
#include "oorexxapi.h"

static size_t answer(const char *label, const char *name, size_t argc, RXSTRING *result)
{
    int used = snprintf(result->strptr, result->strlength, "%s %s %zu", label, name, argc);
    result->strlength = used < 0 ? 0 : (size_t)used;
    return 0;
}

extern "C" size_t RexxEntry PrClassic(const char *name, size_t argc, CONSTRXSTRING *,
                                      const char *, RXSTRING *result)
{
    return answer("classic", name, argc, result);
}

extern "C" size_t RexxEntry PrClassicListed(const char *name, size_t argc, CONSTRXSTRING *,
                                            const char *, RXSTRING *result)
{
    return answer("listed", name, argc, result);
}

extern "C" size_t RexxEntry PRPLAIN(const char *name, size_t argc, CONSTRXSTRING *,
                                    const char *, RXSTRING *result)
{
    return answer("plain", name, argc, result);
}

extern "C" size_t RexxEntry PRBOTH(const char *name, size_t argc, CONSTRXSTRING *,
                                   const char *, RXSTRING *result)
{
    return answer("both", name, argc, result);
}

RexxRoutine0(CSTRING, PrBoth) { return "typed both"; }
RexxRoutine0(CSTRING, PrTyped) { return "typed"; }
RexxRoutine0(CSTRING, PrTypedListed) { return "typed listed"; }
RexxRoutine0(CSTRING, PRTYPEDCAPS) { return "typed caps"; }

static RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(PrTyped, PrTyped),
    REXX_TYPED_ROUTINE(PrBoth, PrBoth),
    REXX_TYPED_ROUTINE(PrTypedAlias, PrTypedListed),
    REXX_TYPED_ROUTINE(PRTYPEDCAPS, PRTYPEDCAPS),
    REXX_CLASSIC_ROUTINE(PrClassic, PrClassic),
    REXX_CLASSIC_ROUTINE(PrClassicAlias, PrClassicListed),
    REXX_LAST_ROUTINE()
};

static RexxPackageEntry pkgreglib_package_entry = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "pkgreglib", "1.0", NULL, NULL, routines, NULL
};

OOREXX_GET_PACKAGE(pkgreglib);
