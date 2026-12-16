// RexxRegisterFunctionDll names a procedure of a library with a package entry, libpkgreglib:
// each registration's call from a program RexxStart runs, which says what the call answers or
// which condition it raises.
#include <stdio.h>
#include <string.h>
#include "rexx.h"

static const char *const procedures[][2] = {
    {"RegTyped", "PrTyped"},             // a typed row's function, listed under its own name
    {"RegTypedListed", "PrTypedListed"}, // a typed row's function, listed under another name
    {"RegTypedAlias", "PrTypedAlias"},   // a typed row's name, which no function has
    {"RegTypedCaps", "prtypedcaps"},     // a typed row's function, found in capitals
    {"RegClassic", "PrClassic"},         // a classic row's function
    {"RegClassicListed", "PrClassicListed"}, // a classic row's function, listed under another name
    {"RegClassicAlias", "PrClassicAlias"},   // a classic row's name, which no function has
    {"RegPlain", "prplain"},
    {"RegBoth", "PrBoth"},               // a typed row's function, beside a classic one in capitals
    {"RegBothLower", "prboth"},          // that classic function, found in capitals             // a function the table does not list, found in capitals
};

static char program[] =
    "parse arg names\n"
    "do name over names~makeArray(' ')\n"
    "  call try name\n"
    "end\n"
    "exit\n"
    "try: procedure\n"
    "  parse arg name\n"
    "  signal on syntax\n"
    "  interpret 'v =' name || '(1, , 3)'\n"
    "  say name rxfuncquery(name) v\n"
    "  return\n"
    "syntax:\n"
    "  say name rxfuncquery(name) 'SYNTAX' condition('o')~code\n"
    "  return\n";

int main()
{
    char names[512] = "";
    for (const auto &entry : procedures)
    {
        RexxReturnCode rc = RexxRegisterFunctionDll(entry[0], "pkgreglib", entry[1]);
        if (rc != 0)
        {
            printf("register %s %d\n", entry[0], (int)rc);
        }
        strcat(names, entry[0]);
        strcat(names, " ");
    }
    CONSTRXSTRING arguments[1];
    MAKERXSTRING(arguments[0], names, strlen(names));
    RXSTRING instore[2];
    MAKERXSTRING(instore[0], program, strlen(program));
    MAKERXSTRING(instore[1], NULL, 0);
    short code = 0;
    RXSTRING result = {0, NULL};
    RexxReturnCode rc = RexxStart(1, arguments, "pkgreg", instore, NULL, RXCOMMAND, NULL, &code, &result);
    printf("rexxstart %d\n", (int)rc);
    for (const auto &entry : procedures)
    {
        RexxDeregisterFunction(entry[0]);
    }
    return 0;
}
