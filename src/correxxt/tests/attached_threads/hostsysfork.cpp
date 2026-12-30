// A host whose programs call SysFork, which would copy the host.
//
// Usage: hostsysfork. Prints what each program says and answers, and the host's own line once.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include "oorexxapi.h"
#include "rexx.h"

static const char trapping[] =
    "signal on syntax\n"
    "say 'forked' SysFork()\n"
    "return 0\n"
    "syntax: say 'trapped' condition('o')~code\n"
    "say 'child' SysWait()\n"
    "return 2\n";
static const char plain[] = "return SysFork()";

static int start(const char *source)
{
    RXSTRING program[2];
    program[0].strptr = const_cast<char *>(source);
    program[0].strlength = strlen(source);
    program[1].strptr = NULL;
    program[1].strlength = 0;
    short code = 0;
    return RexxStart(0, NULL, "started", program, NULL, RXCOMMAND, NULL, &code, NULL);
}

static void call(RexxThreadContext *context, const char *source)
{
    RexxObjectPtr answer =
        context->CallRoutine(context->NewRoutine("called", source, strlen(source)), NULLOBJECT);
    RexxCondition condition;
    memset(&condition, 0, sizeof condition);
    if (context->CheckCondition())
    {
        context->DecodeConditionInfo(context->GetConditionInfo(), &condition);
        context->ClearCondition();
    }
    printf("called %s %ld\n", answer == NULLOBJECT ? "null" : context->ObjectToStringValue(answer),
           (long)condition.code);
}

int main()
{
    // Each line comes as it is said: a program's output is otherwise held (Deviation 40).
    setenv("REXX_UNBUFFERED", "1", 1);
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("started %d\n", start(trapping));
    printf("started %d\n", start(plain));
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
    {
        return 1;
    }
    call(context, trapping);
    call(context, plain);
    instance->Terminate();
    printf("ends\n");
    return 0;
}
