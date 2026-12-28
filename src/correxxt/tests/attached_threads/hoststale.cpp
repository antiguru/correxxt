// An embedding host that goes on using an instance's thread contexts and the instance itself after
// it has terminated the instance and `argv[1]` more.
//
// One context is the creating thread's, the other one of a thread that ended without detaching.
#include <cstdio>
#include <cstdlib>
#include <thread>
#include "oorexxapi.h"

static void use(const char *name, RexxThreadContext *context)
{
    printf("%s string %s\n", name, context->String("a") == NULLOBJECT ? "none" : "made");
    printf("%s condition %d\n", name, (int)context->CheckCondition());
    context->HaltThread();
    context->DetachThread();
    printf("%s detached\n", name);
}

int main(int argc, char *argv[])
{
    RexxInstance *instance = NULL;
    RexxThreadContext *created = NULL, *left = NULL;
    RexxCreateInterpreter(&instance, &created, NULL);
    std::thread([&] {
        instance->AttachThread(&left);
        printf("before %s\n", left->String("a") == NULLOBJECT ? "none" : "made");
    }).join();
    instance->Terminate();
    for (int more = atoi(argv[1]); more > 0; more--)
    {
        RexxInstance *other = NULL;
        RexxThreadContext *context = NULL;
        RexxCreateInterpreter(&other, &context, NULL);
        other->Terminate();
    }
    use("created", created);
    use("left", left);
    RexxThreadContext *attached = NULL;
    printf("attached %d\n", (int)instance->AttachThread(&attached));
    instance->Halt();
    instance->Terminate();
    printf("version %d\n", instance->InterpreterVersion() != 0);
    return 0;
}
