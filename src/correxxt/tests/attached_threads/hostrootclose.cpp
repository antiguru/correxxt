// Terminate from another host thread cannot end the root's native base
// while one admitted native callback still uses the root context.
#include <oorexxapi.h>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <thread>

static std::atomic<bool> entered(false), closing(false), release_body(false);
static std::atomic<bool> body_finished(false), terminated(false), valid(false);

RexxRoutine0(RexxObjectPtr, Hold)
{
    auto value = context->String("held");
    auto text = context->StringData((RexxStringObject)value);
    entered = true;
    while (!release_body)
        std::this_thread::yield();
    valid = text && strcmp(text, "held") == 0 && context->String("still admitted");
    body_finished = true;
    return value;
}
static RexxRoutineEntry routines[] = {REXX_TYPED_ROUTINE(Hold, Hold), REXX_LAST_ROUTINE()};
static RexxPackageEntry pkg = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "RootClose", "1.0", NULL, NULL, routines, NULL
};

int main()
{
    RexxInstance *instance = nullptr;
    RexxThreadContext *root = nullptr;
    if (!RexxCreateInterpreter(&instance, &root, nullptr))
        return 1;
    if (!root->RegisterLibrary("RootClose", &pkg))
        return 2;
    const char *source = "return Hold()";
    auto routine = root->NewRoutine("rootclose", source, strlen(source));
    std::atomic<bool> premature(false);
    std::thread closer([&] {
        while (!entered)
            std::this_thread::yield();
        closing = true;
        instance->Terminate();
        if (!body_finished) premature = true;
        terminated = true;
    });
    std::thread releaser([&] {
        while (!closing)
            std::this_thread::yield();
        std::this_thread::sleep_for(std::chrono::milliseconds(75));
        if (terminated)
            premature = true;
        release_body = true;
    });
    // Do not dereference the returned handle: a concurrent Terminate may
    // end it after the call releases its native entry.
    root->CallRoutine(routine, NULLOBJECT);
    closer.join();
    releaser.join();
    if (premature || !valid || root->NewStringFromAsciiz("after") != NULLOBJECT)
        return 3;
    puts("Terminate waited for admitted root callback");
}
