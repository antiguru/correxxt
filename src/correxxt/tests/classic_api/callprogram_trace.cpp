// Runs each program named on the command line through CallProgram on one
// instance, then terminates it. A condition that a program ends with is
// written to standard error and makes the driver end with status 2, since
// CallProgram itself reports none.
//
// Usage: callprogram_trace <program>...
#include <stdio.h>
#include "oorexxapi.h"

int main(int argc, char **argv)
{
    RexxInstance *instance;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
        return 1;
    int status = 0;
    for (int i = 1; i < argc; i++) {
        context->CallProgram(argv[i], NULL);
        if (context->CheckCondition()) {
            RexxCondition condition;
            context->DecodeConditionInfo(context->GetConditionInfo(), &condition);
            fprintf(stderr, "%s ended with condition code %ld\n", argv[i], (long)condition.code);
            context->ClearCondition();
            status = 2;
        }
    }
    instance->Terminate();
    return status;
}
