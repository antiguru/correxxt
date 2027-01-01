// What a host's signals do once its Rexx programs have ended. The first argument is the case, the
// second the number of the signal the driver sends itself at the case's end. SIGINT is ignored
// from the start and the other actions are the default. A line lists the actions of SIGINT,
// SIGTERM, SIGHUP and SIGPIPE.
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/wait.h>
#define INCL_REXXSAA
#include <rexx.h>
#include <oorexxapi.h>

static void own(int)
{
    (void)!write(1, "own handler\n", 12);
}

static const char *action(int number)
{
    struct sigaction now;
    sigaction(number, NULL, &now);
    return now.sa_handler == SIG_DFL ? "default" : now.sa_handler == SIG_IGN ? "ignored"
           : now.sa_handler == own   ? "own"
                                     : "installed";
}

static void show(const char *when)
{
    printf("%s: %s %s %s %s\n", when, action(SIGINT), action(SIGTERM), action(SIGHUP),
           action(SIGPIPE));
}

// CHANGE(): the host's own code sets two actions while a program runs.
static size_t Change(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING ret)
{
    signal(SIGTERM, own);
    signal(SIGPIPE, SIG_IGN);
    ret->strlength = 0;
    return 0;
}

// Says what a SIGTERM does to a child forked here.
static void child(const char *when)
{
    pid_t child = fork();
    if (child == 0)
    {
        usleep(3000000);
        _exit(0);
    }
    usleep(100000);
    kill(child, SIGTERM);
    int status = 0;
    waitpid(child, &status, 0);
    printf("a child %s: %s\n", when, WIFSIGNALED(status) ? "ended" : "went on");
}

// FORKS(): forks a child while a program runs.
static size_t Forks(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING ret)
{
    child("of a native function");
    ret->strlength = 0;
    return 0;
}

// TERMINATE(): sends the driver a SIGTERM.
static size_t Terminate(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING ret)
{
    kill(getpid(), SIGTERM);
    ret->strlength = 1;
    ret->strptr[0] = '0';
    return 0;
}

static int start(const char *source, RXSTRING *result = NULL)
{
    RXSTRING instore[2] = {{strlen(source), (char *)source}, {0, NULL}};
    RXSTRING unused = {0, NULL};
    short code = 0;
    return RexxStart(0, NULL, "started", instore, NULL, RXCOMMAND, NULL, &code,
                     result != NULL ? result : &unused);
}

static void call(RexxThreadContext *context, const char *source)
{
    RexxRoutineObject routine = context->NewRoutine("called", source, strlen(source));
    RexxObjectPtr result = context->CallRoutine(routine, context->NewArray(0));
    printf("called: %s\n", result == NULLOBJECT ? "(none)" : context->CString(result));
    context->ClearCondition();
}

int main(int, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    alarm(60);
    const char *which = argv[1];
    signal(SIGINT, SIG_IGN);
    signal(SIGTERM, SIG_DFL);
    signal(SIGHUP, SIG_DFL);
    signal(SIGPIPE, SIG_DFL);
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    if (strcmp(which, "handler") == 0)
    {
        signal(SIGTERM, own);
    }
    RexxRegisterFunctionExe("CHANGE", (REXXPFN)Change);
    RexxRegisterFunctionExe("FORKS", (REXXPFN)Forks);
    RexxRegisterFunctionExe("TERMINATE", (REXXPFN)Terminate);
    const char *halts = "signal on halt; address system 'kill -INT' SysQueryProcess('PID');"
                        "call syssleep 5; return 'not halted'; halt: return 'halted'";
    if (strcmp(which, "idle") == 0 || strcmp(which, "terminated") == 0)
    {
        RexxCreateInterpreter(&instance, &context, NULL);
        start("exit");
        show("while the instance lives");
        call(context, halts);
        kill(getpid(), SIGINT);
        usleep(100000);
        instance->Halt();
        context->HaltThread();
        call(context, halts);
    }
    else if (strcmp(which, "untouched") == 0)
    {
        // No callback or guest activation has run. Even an idle root which
        // never started a vacancy server must pass the host's signal on.
        RexxCreateInterpreter(&instance, &context, NULL);
    }
    else if (strcmp(which, "forks") == 0)
    {
        start("call forks");
        RexxCreateInterpreter(&instance, &context, NULL);
        child("beside an idle instance");
        call(context, halts);
    }
    else if (strcmp(which, "takes") == 0)
    {
        // The program takes the SIGTERM, so the host lives on.
        RXSTRING result = {0, NULL};
        start("signal on halt; call terminate; call syssleep 5; return 'not halted';"
              "halt: return 'halted'",
              &result);
        printf("trapped: %.*s\n", (int)result.strlength, result.strptr);
        printf("untrapped: %d\n", start("call terminate; call syssleep 5"));
    }
    else if (strcmp(which, "fails") == 0)
    {
        RexxCreateInterpreter(&instance, &context, NULL);
        const char *source = "return terminate() + syssleep(5) + 'a'";
        context->CallRoutine(context->NewRoutine("called", source, strlen(source)),
                             context->NewArray(0));
        usleep(200000);
    }
    else
    {
        start(strcmp(which, "changed") == 0 ? "call change" : "exit");
    }
    if (strcmp(which, "terminated") == 0)
    {
        instance->Terminate();
    }
    show("at the end");
    kill(getpid(), atoi(argv[2]));
    usleep(200000);
    printf("alive\n");
    if (instance != NULL && strcmp(which, "terminated") != 0)
    {
        instance->Terminate();
    }
    return 0;
}
