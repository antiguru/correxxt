// Runs each program named on the command line through CallProgram on one
// instance, then terminates it.
//
// Usage: callprogram_trace <program>...
#include "oorexxapi.h"

int main(int argc, char **argv)
{
    RexxInstance *instance;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
        return 1;
    for (int i = 1; i < argc; i++)
        context->CallProgram(argv[i], NULL);
    instance->Terminate();
    return 0;
}
