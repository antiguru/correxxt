// A classic subcommand handler for `CLS` and a context command exit for `EXT`,
// each answering every command with the FAILURE flag and a return code, then
// `status_failure.rex` run with both in place.
#include <string.h>
#include "oorexxapi.h"

static RexxReturnCode REXXENTRY subcom(PCONSTRXSTRING, unsigned short *flags, PRXSTRING retc)
{
    *flags = RXSUBCOM_FAILURE;
    strcpy(retc->strptr, "5");
    retc->strlength = 1;
    return 0;
}

static int REXXENTRY commandExit(RexxExitContext *, int, int, PEXIT parm)
{
    RXCMDHST_PARM *command = (RXCMDHST_PARM *)parm;
    if (command->rxcmd_addressl != 3 || memcmp(command->rxcmd_address, "EXT", 3) != 0)
        return RXEXIT_NOT_HANDLED;
    command->rxcmd_flags.rxfcfail = 1;
    strcpy(command->rxcmd_retc.strptr, "6");
    command->rxcmd_retc.strlength = 1;
    return RXEXIT_HANDLED;
}

int main()
{
    RexxRegisterSubcomExe("CLS", (REXXPFN)subcom, NULL);
    RexxContextExit exits[] = { { commandExit, RXCMD }, { NULL, 0 } };
    RexxOption options[2] = {};
    options[0].optionName = DIRECT_EXITS;
    options[0].option = (POINTER)exits;
    RexxInstance *instance;
    RexxThreadContext *thread;
    if (!RexxCreateInterpreter(&instance, &thread, options))
        return 1;
    thread->CallProgram("status_failure.rex", NULL);
    int failed = thread->CheckCondition();
    instance->Terminate();
    RexxDeregisterSubcom("CLS", NULL);
    return failed;
}
