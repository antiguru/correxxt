// An embedding host that calls the prolog of a package it loaded, from the thread that made the
// instance and from an attached thread, with no Rexx code running on either.
#include <cstdio>
#include <cstring>
#include <thread>
#include "oorexxapi.h"

static RexxInstance *instance;

static void call(const char *name, RexxThreadContext *context)
{
    const char *source = "return 'prolog' arg(1)\n::routine a public\nreturn 1\n";
    RexxPackageObject package = context->LoadPackageFromData("p", source, strlen(source));
    RexxObjectPtr prolog = context->SendMessage0(package, "PROLOG");
    RexxObjectPtr answer =
        context->CallRoutine((RexxRoutineObject)prolog, context->ArrayOfOne(context->String(name)));
    printf("%s %s %d\n", name, answer == NULLOBJECT ? "none" : context->ObjectToStringValue(answer),
        (int)context->CheckCondition());
}

int main()
{
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL)) {
        return 9;
    }
    call("creating", context);
    std::thread([] {
        RexxThreadContext *attached;
        instance->AttachThread(&attached);
        call("attached", attached);
        attached->DetachThread();
    }).join();
    instance->Terminate();
    return 0;
}
