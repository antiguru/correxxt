// RexxStart of the program the second argument names, with an RXHLT exit where the first
// argument is "exit" and with no exits where it is "none". RexxStart takes SIGINT and halts the
// program on it, as the rexx command does. The exit never answers halt itself; it prints each
// clear.
#include <stdio.h>
#include <string.h>
#include <rexx.h>

static int REXXENTRY haltExit(int, int subfunction, PEXIT parms)
{
    if (subfunction == RXHLTCLR)
    {
        printf("clear\n");
        return RXEXIT_HANDLED;
    }
    ((RXHLTTST_PARM *)parms)->rxhlt_flags.rxfhhalt = 0;
    return RXEXIT_HANDLED;
}

int main(int, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    RexxRegisterExitExe("HALTEXIT", (REXXPFN)haltExit, NULL);
    RXSYSEXIT exits[] = { { "HALTEXIT", RXHLT }, { NULL, RXENDLST } };
    bool installed = strcmp(argv[1], "exit") == 0;
    short s = 0;
    RXSTRING r = {0, NULL};
    int rc = RexxStart(0, NULL, argv[2], NULL, NULL, RXCOMMAND, installed ? exits : NULL, &s, &r);
    printf("rc=%d\n", rc);
    RexxDeregisterExit("HALTEXIT", NULL);
    return 0;
}
