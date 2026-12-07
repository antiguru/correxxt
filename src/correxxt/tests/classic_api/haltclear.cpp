// A host whose RXHLT exit holds a halt flag: the test answers halt once the
// program has set ARM, and keeps answering it until the clear exit is called.
// Each program it runs prints what it sees; the driver prints each clear.
#include <stdio.h>
#include "oorexxapi.h"

static bool halted;

static int REXXENTRY haltExit(RexxExitContext *context, int, int subfunction, PEXIT parms)
{
    if (subfunction == RXHLTCLR)
    {
        printf("clear\n");
        halted = false;
        return RXEXIT_HANDLED;
    }
    if (!halted && context->GetContextVariable("ARM") != NULLOBJECT)
    {
        context->DropContextVariable("ARM");
        halted = true;
    }
    ((RXHLTTST_PARM *)parms)->rxhlt_flags.rxfhhalt = halted ? 1 : 0;
    return RXEXIT_HANDLED;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    RexxContextExit exits[] = { { haltExit, RXHLT }, { NULL, 0 } };
    RexxOption options[2] = {};
    options[0].optionName = DIRECT_EXITS;
    options[0].option = (POINTER)exits;
    RexxInstance *instance;
    RexxThreadContext *thread;
    if (!RexxCreateInterpreter(&instance, &thread, options))
        return 1;
    for (int i = 1; i < argc; i++)
    {
        halted = false;
        printf("-- %s\n", argv[i]);
        thread->CallProgram(argv[i], NULL);
        if (thread->CheckCondition())
        {
            RexxCondition condition;
            thread->DecodeConditionInfo(thread->GetConditionInfo(), &condition);
            printf("condition %ld.%ld\n", (long)(condition.code / 1000),
                   (long)(condition.code % 1000));
            thread->ClearCondition();
        }
    }
    instance->Terminate();
    return 0;
}
