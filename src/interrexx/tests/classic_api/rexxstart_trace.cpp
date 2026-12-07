// Runs each program named on the command line through RexxStart three times,
// as a command, a subroutine and a function, writing the call type to stderr
// before each run.
//
// Usage: rexxstart_trace <program>...
#include <stdio.h>
#include <rexx.h>

int main(int argc, char **argv)
{
    static const struct { const char *name; int type; } types[] = {
        { "command", RXCOMMAND },
        { "subroutine", RXSUBROUTINE },
        { "function", RXFUNCTION },
    };
    for (int i = 1; i < argc; i++) {
        for (const auto &type : types) {
            fprintf(stderr, "-- %s\n", type.name);
            fflush(stderr);
            short rc;
            RXSTRING result;
            result.strptr = NULL;
            result.strlength = 0;
            RexxStart(0, NULL, argv[i], NULL, "CMD", type.type, NULL, &rc, &result);
            if (result.strptr != NULL)
                RexxFreeMemory(result.strptr);
        }
    }
    return 0;
}
