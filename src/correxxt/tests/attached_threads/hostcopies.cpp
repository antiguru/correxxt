// A host creates twelve instances, the first six one after the other and the rest three at a time,
// each of which runs a program. It prints what each run answers.
//
// Usage: hostcopies PROGRAM.
#include <cstdio>
#include "oorexxapi.h"

static int count = 0;

static void run(RexxThreadContext *context, const char *program)
{
    RexxObjectPtr answer = context->CallProgram(program, NULLOBJECT);
    printf("%d %s\n", ++count,
           answer == NULLOBJECT ? "null" : context->ObjectToStringValue(answer));
}

int main(int, char **argv)
{
    for (int most = 1; most <= 3; most += 2)
    {
        for (int turn = 0; turn < 6 / most; turn++)
        {
            RexxInstance *instances[3];
            RexxThreadContext *contexts[3];
            for (int one = 0; one < most; one++)
            {
                if (!RexxCreateInterpreter(&instances[one], &contexts[one], NULL))
                {
                    return 1;
                }
            }
            // The last one first, so that one that has ended leaves others running.
            for (int one = most - 1; one >= 0; one--)
            {
                run(contexts[one], argv[1]);
                instances[one]->Terminate();
            }
        }
    }
    return 0;
}
