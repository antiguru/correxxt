// RexxStart's short return code for each argument, which `ret.rex` returns as its result.
#include <stdio.h>
#include <string.h>
#include "rexx.h"

int main(int argc, char **argv)
{
    for (int i = 1; i < argc; i++)
    {
        CONSTRXSTRING a;
        a.strptr = argv[i];
        a.strlength = strlen(argv[i]);
        short s = -99;
        RXSTRING r = {0, NULL};
        int rc = RexxStart(1, &a, "ret.rex", NULL, NULL, RXCOMMAND, NULL, &s, &r);
        printf("%s: rc=%d short=%d\n", argv[i], rc, s);
        RexxFreeMemory(r.strptr);
    }
    return 0;
}
