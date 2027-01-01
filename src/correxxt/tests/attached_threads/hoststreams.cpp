// The host's ordinary native base is not a Rexx activation. Each CallRoutine
// or CallProgram starts a fresh stream table; its nested external program
// shares the caller's position.
#include <cstdio>
#include <cstring>
#include <thread>
#include "oorexxapi.h"

static bool check(RexxThreadContext *context, const char *label, RexxObjectPtr answer)
{
    const char *text = answer ? context->ObjectToStringValue(answer) : "null";
    printf("%s %s\n", label, text);
    return strcmp(text, "first second") == 0 && !context->CheckCondition();
}

int main()
{
    FILE *data = fopen("hoststream-data", "w");
    if (!data)
        return 1;
    fputs("first\nsecond\nthird\n", data);
    fclose(data);
    FILE *next = fopen("hoststream-next.rex", "w");
    if (!next)
        return 2;
    fputs("return linein('hoststream-data')\n", next);
    fclose(next);

    const char *source =
        "first = linein('hoststream-data'); call 'hoststream-next.rex'; return first result";
    FILE *outer = fopen("hoststream-outer.rex", "w");
    if (!outer)
        return 2;
    fputs(source, outer);
    fclose(outer);

    RexxInstance *instance = nullptr;
    RexxThreadContext *context = nullptr;
    if (!RexxCreateInterpreter(&instance, &context, nullptr))
        return 3;
    RexxRoutineObject routine = context->NewRoutine("hoststreams", source, strlen(source));
    bool ok = routine != nullptr;
    for (int i = 0; i < 2 && ok; ++i)
    {
        if (!check(context, "routine", context->CallRoutine(routine, NULLOBJECT)))
            ok = false;
        if (!check(context, "program", context->CallProgram("hoststream-outer.rex", NULLOBJECT)))
            ok = false;
    }
    std::thread other([&] {
        RexxThreadContext *attached = nullptr;
        if (!instance->AttachThread(&attached)) {
            ok = false;
            return;
        }
        for (int i = 0; i < 2; ++i)
        {
            if (!check(attached, "attached routine", attached->CallRoutine(routine, NULLOBJECT)))
                ok = false;
            if (!check(attached, "attached program",
                       attached->CallProgram("hoststream-outer.rex", NULLOBJECT)))
                ok = false;
        }
        attached->DetachThread();
    });
    other.join();
    instance->Terminate();
    remove("hoststream-data");
    remove("hoststream-next.rex");
    remove("hoststream-outer.rex");
    return ok ? 0 : 4;
}
