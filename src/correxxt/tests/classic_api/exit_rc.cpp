// A SAY exit that raises an ERROR condition from a condition object whose RC
// entry is an array, for each line `raise`, and lets every other line through.
// The program decides which traps are in force.
#include <stdio.h>
#include <string.h>
#include "oorexxapi.h"

static int REXXENTRY sayExit(RexxExitContext *context, int, int, PEXIT parm)
{
    RXSIOSAY_PARM *say = (RXSIOSAY_PARM *)parm;
    if (say->rxsio_string.strlength != 5 || memcmp(say->rxsio_string.strptr, "raise", 5) != 0)
        return RXEXIT_NOT_HANDLED;
    RexxDirectoryObject condition = context->NewDirectory();
    context->DirectoryPut(condition, context->String("ERROR"), "CONDITION");
    RexxArrayObject rc = context->NewArray(2);
    context->ArrayPut(rc, context->String("x"), 1);
    context->DirectoryPut(condition, rc, "RC");
    context->RaiseConditionObject(condition);
    return RXEXIT_HANDLED;
}

int main()
{
    RexxContextExit exits[] = { { sayExit, RXSIO }, { NULL, 0 } };
    RexxOption options[2] = {};
    options[0].optionName = DIRECT_EXITS;
    options[0].option = (POINTER)exits;
    RexxInstance *instance;
    RexxThreadContext *thread;
    if (!RexxCreateInterpreter(&instance, &thread, options))
        return 1;
    thread->CallProgram("exit_rc.rex", NULL);
    int failed = thread->CheckCondition();
    instance->Terminate();
    return failed;
}
