// A classic initialization and termination exit that each ask the variable pool for the private
// PARM and PARM.n of the program or routine that begins or ends. The program is started as a
// subroutine and as a command.
#include <stdio.h>
#include <string.h>
#include "rexx.h"

static int ask(const char *name, char *value, size_t size, size_t *length)
{
    SHVBLOCK block;
    memset(&block, 0, sizeof block);
    block.shvcode = RXSHV_PRIV;
    block.shvname.strptr = name;
    block.shvname.strlength = block.shvnamelen = strlen(name);
    block.shvvalue.strptr = value;
    block.shvvalue.strlength = block.shvvaluelen = size;
    int code = RexxVariablePool(&block);
    *length = code == RXSHV_OK ? block.shvvalue.strlength : 0;
    return code;
}

static int REXXENTRY Exit(int code, int, PEXIT)
{
    char value[256];
    size_t length;
    ask("PARM", value, sizeof value, &length);
    printf("%s PARM %.*s", code == RXINI ? "begins" : "ends", (int)length, value);
    int count = length == 1 ? value[0] - '0' : 0;
    for (int index = 1; index <= count; index++) {
        char name[16];
        snprintf(name, sizeof name, "PARM.%d", index);
        ask(name, value, sizeof value, &length);
        printf(" '%.*s'", (int)length, value);
    }
    printf("\n");
    return RXEXIT_HANDLED;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc < 2 || RexxRegisterExitExe("INIPARM", (REXXPFN)Exit, NULL) != RXEXIT_OK)
        return 1;
    char exit[] = "INIPARM";
    RXSYSEXIT exits[] = {{exit, RXINI}, {exit, RXTER}, {NULL, RXENDLST}};
    CONSTRXSTRING arguments[2];
    MAKERXSTRING(arguments[0], "one", 3);
    MAKERXSTRING(arguments[1], "two", 3);
    const int types[] = {RXSUBROUTINE, RXCOMMAND};
    for (int type : types) {
        short rc = 0;
        RXSTRING result;
        MAKERXSTRING(result, NULL, 0);
        int code = RexxStart(2, arguments, argv[1], NULL, NULL, type, exits, &rc, &result);
        printf("RexxStart %d\n", code);
    }
    return 0;
}
