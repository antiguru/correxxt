// A halting signal that comes while the host's DisplayCondition writes a long report to standard
// error, a pipe that nobody reads. The host ignores SIGINT, so the signal ends nothing else.
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <rexx.h>
#include <oorexxapi.h>

static void *interrupter(void *)
{
    usleep(1000000);
    kill(getpid(), SIGINT);
    return NULL;
}

int main()
{
    signal(SIGINT, SIG_IGN);
    alarm(20);
    int filled[2];
    if (pipe(filled) != 0 || dup2(filled[1], 2) < 0)
    {
        return 2;
    }
    RexxInstance *instance;
    RexxThreadContext *context;
    RexxCreateInterpreter(&instance, &context, NULL);
    // The report has a line for each of the calls.
    const char *source = "call f 5000; return; f: procedure; arg n; if n = 0 then x = 1 / 0;"
                         "call f n - 1; return";
    context->CallRoutine(context->NewRoutine("called", source, strlen(source)),
                         context->NewArray(0));
    pthread_t thread;
    pthread_create(&thread, NULL, interrupter, NULL);
    wholenumber_t shown = context->DisplayCondition();
    pthread_join(thread, NULL);
    printf("displayed %d\n", (int)shown);
    context->ClearCondition();
    instance->Terminate();
    return 0;
}
