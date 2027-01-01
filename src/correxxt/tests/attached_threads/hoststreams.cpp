// The host's ordinary native base is not a Rexx activation. Each CallRoutine
// starts a fresh stream table; its nested routine shares the caller's position.
#include <cstdio>
#include <cstring>
#include <thread>
#include "oorexxapi.h"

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

    RexxInstance *instance = nullptr;
    RexxThreadContext *context = nullptr;
    if (!RexxCreateInterpreter(&instance, &context, nullptr))
        return 3;
    const char *source =
        "first = linein('hoststream-data'); call 'hoststream-next.rex'; return first result";
    RexxRoutineObject routine = context->NewRoutine("hoststreams", source, strlen(source));
    bool ok = routine != nullptr;
    for (int i = 0; i < 2 && ok; ++i)
    {
        RexxObjectPtr answer = context->CallRoutine(routine, NULLOBJECT);
        const char *text = answer ? context->ObjectToStringValue(answer) : "null";
        printf("%s\n", text);
        ok = strcmp(text, "first second") == 0 && !context->CheckCondition();
    }
    std::thread other([&] {
        RexxThreadContext *attached = nullptr;
        if (!instance->AttachThread(&attached)) {
            ok = false;
            return;
        }
        for (int i = 0; i < 2; ++i)
        {
            RexxObjectPtr answer = attached->CallRoutine(routine, NULLOBJECT);
            const char *text = answer ? attached->ObjectToStringValue(answer) : "null";
            printf("attached %s\n", text);
            if (strcmp(text, "first second") != 0 || attached->CheckCondition())
                ok = false;
        }
        attached->DetachThread();
    });
    other.join();
    instance->Terminate();
    remove("hoststream-data");
    remove("hoststream-next.rex");
    return ok ? 0 : 4;
}
