// A program built with -DDRIVER: turns on the external trace of an embedding instance while it
// runs no call of the host's, in the way the scenario names, and runs `idle.rex`, which it writes,
// through `CallProgram` where the scenario does. It prints what the call answers and `terminated`
// once `Terminate` has returned. The scenarios: `fresh`, `SetTrace(1)` before the call; `after`,
// `SetTrace(1)` once the call has returned; `thread`, `SetThreadTrace(1)` on the instance's own
// thread context before the call; `attached`, `SetTrace(1)` from a thread that attaches to the
// instance and detaches again, before the call; `rxtrace`, the instance created with `RXTRACE`
// set to `ON` and no call made.
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "oorexxapi.h"

static RexxInstance *instance;

static void *attach_and_trace(void *)
{
    RexxThreadContext *attached;
    if (instance->AttachThread(&attached))
    {
        instance->SetTrace(1);
        attached->DetachThread();
    }
    return NULL;
}

static void call(RexxThreadContext *thread, const char *scenario)
{
    RexxObjectPtr result = thread->CallProgram("idle.rex", NULL);
    printf("%s %s\n", scenario,
           thread->CheckCondition() ? "condition" : (result ? thread->ObjectToStringValue(result) : "nil"));
    thread->ClearCondition();
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    const char *scenario = argc > 1 ? argv[1] : "";
    FILE *program = fopen("idle.rex", "w");
    if (program == NULL)
    {
        return 1;
    }
    fputs("return 3\n", program);
    fclose(program);
    if (strcmp(scenario, "rxtrace") == 0)
    {
        setenv("RXTRACE", "ON", 1);
    }
    RexxThreadContext *thread;
    if (!RexxCreateInterpreter(&instance, &thread, NULL))
    {
        printf("create failed\n");
        return 1;
    }
    if (strcmp(scenario, "fresh") == 0)
    {
        instance->SetTrace(1);
        call(thread, scenario);
    }
    else if (strcmp(scenario, "after") == 0)
    {
        call(thread, scenario);
        instance->SetTrace(1);
    }
    else if (strcmp(scenario, "thread") == 0)
    {
        thread->SetThreadTrace(1);
        call(thread, scenario);
    }
    else if (strcmp(scenario, "attached") == 0)
    {
        pthread_t other;
        if (pthread_create(&other, NULL, attach_and_trace, NULL) == 0)
        {
            pthread_join(other, NULL);
        }
        call(thread, scenario);
    }
    instance->Terminate();
    printf("terminated\n");
    return 0;
}
