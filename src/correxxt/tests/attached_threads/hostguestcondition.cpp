// A host's native base is the caller of an outermost Rexx routine or program.
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <thread>
#include "oorexxapi.h"

static bool check(RexxThreadContext *context, const char *owner, bool program,
                  const char *form, const char *source, const char *entry,
                  const char *expected)
{
    RexxObjectPtr answer = NULLOBJECT;
    if (program)
    {
        FILE *file = fopen("guestcondition.rex", "w");
        if (!file)
            return false;
        fputs(source, file);
        fclose(file);
        answer = context->CallProgram("guestcondition.rex", NULLOBJECT);
        remove("guestcondition.rex");
    }
    else
    {
        RexxRoutineObject routine = context->NewRoutine("guestcondition", source, strlen(source));
        if (routine == NULLOBJECT)
            return false;
        answer = context->CallRoutine(routine, NULLOBJECT);
    }
    bool pending = context->CheckCondition();
    RexxDirectoryObject info = pending ? context->GetConditionInfo() : NULLOBJECT;
    RexxObjectPtr condition = info ? context->DirectoryAt(info, "CONDITION") : NULLOBJECT;
    RexxObjectPtr value = entry ? (info ? context->DirectoryAt(info, entry) : NULLOBJECT) : answer;
    const char *name = condition ? context->ObjectToStringValue(condition) : "none";
    const char *text = value ? context->ObjectToStringValue(value) : "none";
    printf("%s %s %s %s %s\n", owner, program ? "program" : "routine", form, name, text);
    bool ok = pending && strcmp(name, "USER BOOM") == 0 && strcmp(text, expected) == 0;
    context->ClearCondition();
    return ok && !context->CheckCondition();
}

static bool run(RexxThreadContext *context, const char *owner)
{
    bool ok = true;
    for (bool program : {false, true})
    {
        if (!check(context, owner, program, "exit",
                   "raise user boom description 'd' additional 'a'", "DESCRIPTION", "d"))
            ok = false;
        if (!check(context, owner, program, "return", "raise user boom return 'r'", nullptr, "r"))
            ok = false;
    }
    return ok;
}

int main()
{
    RexxInstance *instance = nullptr;
    RexxThreadContext *context = nullptr;
    if (!RexxCreateInterpreter(&instance, &context, nullptr))
        return 1;
    bool root = run(context, "creating");
    bool other = false;
    std::thread worker([&] {
        RexxThreadContext *attached = nullptr;
        if (instance->AttachThread(&attached))
        {
            other = run(attached, "attached");
            attached->DetachThread();
        }
    });
    worker.join();
    instance->Terminate();
    return root && other ? 0 : 2;
}
