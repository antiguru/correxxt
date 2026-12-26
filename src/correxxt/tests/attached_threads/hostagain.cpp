// An embedding host that does the same thing again after something changed.
//
// Usage: hostagain package | hostagain limit.
//
// * `package`: four instances, one after the other, run a program that requires a package in the
//   current directory. The host writes another text of the same length into the package's file
//   before the last one. Each run prints what the package answers and how often its class was
//   asked, in that instance.
// * `limit`: the creating thread calls a routine, lowers the limit on its stack to 1 MiB, and
//   calls one that recurses without end. It prints the code of the condition the call left.
#include <cstdio>
#include <cstring>
#include <sys/resource.h>
#include "oorexxapi.h"

static void write_file(const char *name, const char *text)
{
    FILE *file = fopen(name, "w");
    fputs(text, file);
    fclose(file);
}

static void write_package(const char *answer)
{
    char text[256];
    snprintf(text, sizeof text,
             "::class part public\n::method asked class\n  expose asked\n"
             "  if \\asked~datatype('W') then asked = 0\n  asked += 1\n"
             "  return '%s' asked\n",
             answer);
    write_file("part.cls", text);
}

static int package()
{
    write_file("whole.rex", ".part~asked\nreturn .part~asked\n::requires 'part.cls'\n");
    write_package("first");
    for (int run = 1; run <= 4; run++)
    {
        if (run == 4)
        {
            write_package("other");
        }
        RexxInstance *instance = NULL;
        RexxThreadContext *context = NULL;
        if (!RexxCreateInterpreter(&instance, &context, NULL))
        {
            return 1;
        }
        RexxObjectPtr answer = context->CallProgram("./whole.rex", NULLOBJECT);
        printf("%d %s\n", run, answer == NULLOBJECT ? "null" : context->ObjectToStringValue(answer));
        instance->Terminate();
    }
    return 0;
}

static RexxObjectPtr call(RexxThreadContext *context, const char *source)
{
    return context->CallRoutine(context->NewRoutine("called", source, strlen(source)), NULLOBJECT);
}

static int limit()
{
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
    {
        return 1;
    }
    printf("%s\n", context->ObjectToStringValue(call(context, "return 'called'")));
    struct rlimit stack;
    getrlimit(RLIMIT_STACK, &stack);
    stack.rlim_cur = 1 << 20;
    setrlimit(RLIMIT_STACK, &stack);
    call(context, "deeper: interpret 'call deeper'");
    RexxCondition condition;
    memset(&condition, 0, sizeof condition);
    RexxDirectoryObject object = context->GetConditionInfo();
    if (object != NULLOBJECT)
    {
        context->DecodeConditionInfo(object, &condition);
    }
    context->ClearCondition();
    printf("code %ld\n", (long)condition.code);
    instance->Terminate();
    return 0;
}

int main(int argc, char **argv)
{
    return strcmp(argv[1], "package") == 0 ? package() : limit();
}
