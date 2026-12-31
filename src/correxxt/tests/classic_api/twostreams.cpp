// What a halting signal that one instance's program takes leaves another instance's writes. The
// first argument names the standard stream, `error` or `output`, that the driver puts a pipe on.
// The first instance runs a routine that traps a SIGINT. Then the second, the first and a third
// one, which is only created then, each write more to the stream than the pipe takes, and the
// driver reads the pipe only a second after each write has begun.
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <rexx.h>
#include <oorexxapi.h>

static int report;
static int filled[2];
static const size_t length = 300 * 1024;

static void *reader(void *read_bytes)
{
    size_t &total = *(size_t *)read_bytes;
    usleep(1000000);
    char buffer[4096];
    ssize_t got = 1;
    // Each write ends with a line end.
    while (got > 0 && (got = read(filled[0], buffer, sizeof buffer)) > 0)
    {
        total += got;
        if (buffer[got - 1] == '\n')
        {
            break;
        }
    }
    return NULL;
}

static void call(const char *who, RexxThreadContext *context, const char *source)
{
    RexxRoutineObject routine = context->NewRoutine("called", source, strlen(source));
    RexxObjectPtr result = context->CallRoutine(routine, context->NewArray(0));
    dprintf(report, "%s: %s\n", who, result == NULLOBJECT ? "(none)" : context->CString(result));
    context->ClearCondition();
}

static void write_late(const char *who, RexxThreadContext *context, const char *name)
{
    char source[256];
    snprintf(source, sizeof source,
             "return lineout('%s', copies('b', %zu)) stream('%s', 's')", name, length - 1, name);
    size_t total = 0;
    pthread_t thread;
    pthread_create(&thread, NULL, reader, &total);
    call(who, context, source);
    // A write that broke off ends no line, so the reader is told to stop.
    if (write(filled[1], "\n", 1) == 1)
    {
        pthread_join(thread, NULL);
    }
    dprintf(report, "%s\n", total >= length ? "whole" : "cut");
    if (total == length)
    {
        char rest;
        (void)!read(filled[0], &rest, 1);
    }
}

int main(int, char **argv)
{
    alarm(30);
    int stream = strcmp(argv[1], "error") == 0 ? 2 : 1;
    const char *name = stream == 2 ? "STDERR" : "STDOUT";
    report = dup(1);
    if (report < 0 || pipe(filled) != 0 || dup2(filled[1], stream) < 0)
    {
        return 2;
    }
    RexxInstance *first, *second, *third;
    RexxThreadContext *one, *two, *three;
    RexxCreateInterpreter(&first, &one, NULL);
    RexxCreateInterpreter(&second, &two, NULL);
    call("first", one,
         "signal on halt; address system 'kill -INT' SysQueryProcess('PID');"
         "call syssleep 5; return 'not halted'; halt: return 'halted'");
    write_late("second", two, name);
    write_late("first", one, name);
    RexxCreateInterpreter(&third, &three, NULL);
    write_late("third", three, name);
    third->Terminate();
    second->Terminate();
    first->Terminate();
    return 0;
}
