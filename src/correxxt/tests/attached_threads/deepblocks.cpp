// A host that runs deeply nested blocks through a thread context on a thread with a small stack.
//
// Usage: deepblocks. Prints a line for each kind of block that ran.
#include <cstdio>
#include <cstring>
#include <pthread.h>
#include "oorexxapi.h"

static void *run(void *)
{
    RexxInstance *instance;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
    {
        printf("no instance\n");
        return NULL;
    }
    const char *source =
        "interpret copies('do;', 20000) \"say 'do';\" copies('end;', 20000)\n"
        "interpret copies('if 1 then ', 20000) \"say 'if'\"\n"
        "interpret copies('select; when 1 then do;', 20000) \"say 'select';\" copies('end; end;', 20000)";
    RexxRoutineObject routine = context->NewRoutine("blocks", source, strlen(source));
    context->CallRoutine(routine, context->NewArray(0));
    if (context->CheckCondition())
    {
        printf("a condition\n");
    }
    instance->Terminate();
    return NULL;
}

int main()
{
    pthread_attr_t attributes;
    pthread_attr_init(&attributes);
    pthread_attr_setstacksize(&attributes, 1024 * 1024);
    pthread_t thread;
    if (pthread_create(&thread, &attributes, run, NULL) != 0)
    {
        printf("no thread\n");
        return 1;
    }
    pthread_join(thread, NULL);
    return 0;
}
