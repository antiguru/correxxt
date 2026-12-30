// An embedding host whose instance is ended from other threads while the thread that created it
// runs Rexx code through the instance's own thread context.
//
// Usage: hostended [enders [again|check|attached]]
//
// The host creates an instance and starts `enders` threads, one by default, that each wait 300 ms
// and call `Terminate`. The creating thread meanwhile calls, through the root context, a routine
// that sleeps a second and returns 7; once the call has answered it prints whether it answered an
// object. Each thread prints `terminated` after that, once its `Terminate` has returned, or
// `terminated early` if that was before the routine had slept. The creating thread prints `end`
// once they have ended. With `again`, the creating thread then asks the root context for a
// routine once more and prints whether it got one. With `check`, the creating thread calls
// `CheckCondition` and `NewStringFromAsciiz` through the root context from the moment the call has
// answered until every `Terminate` has returned, at least once, and prints `refused` once it has
// ended if any string was refused. With `attached`, once the creating thread's call has answered, a
// thread attached to the instance runs a routine whose native function waits until an ending
// thread is in `Terminate`, which then waits for that function. The function then calls
// `CheckCondition` and `NewStringFromAsciiz` through the root context ten times, and prints how
// many strings were refused.
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <pthread.h>
#include <unistd.h>
#include "oorexxapi.h"

static RexxInstance *instance;
static RexxThreadContext *root;
static std::atomic<int> ended{0};
static std::atomic<bool> answered{false};
static std::atomic<bool> ending{false};
// When a `Terminate` can return at the earliest: the routine sleeps until then or longer.
static std::chrono::steady_clock::time_point slept;

RexxRoutine0(int, Reach)
{
    while (!answered.load() || !ending.load()) {
        usleep(10000);
    }
    usleep(200000);
    int refused = 0;
    for (int at = 0; at < 10; at++) {
        root->CheckCondition();
        refused += root->NewStringFromAsciiz("x") == nullptr;
    }
    std::printf("reach refused %d\n", refused);
    std::fflush(stdout);
    return refused;
}

static RexxRoutineEntry routines[] = {REXX_TYPED_ROUTINE(Reach, Reach), REXX_LAST_ROUTINE()};
static RexxPackageEntry package = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "Ended", "1.0", NULL, NULL, routines, NULL};

static void *reacher(void *) {
    RexxThreadContext *context;
    if (!instance->AttachThread(&context)) {
        std::puts("no attachment");
        return nullptr;
    }
    const char *source = "return reach()";
    RexxRoutineObject routine = context->NewRoutine("a", source, std::strlen(source));
    if (routine != nullptr) {
        context->CallRoutine(routine, NULLOBJECT);
    }
    context->DetachThread();
    return nullptr;
}

static void *ender(void *) {
    usleep(300000);
    ending.store(true);
    instance->Terminate();
    bool early = std::chrono::steady_clock::now() < slept;
    // The call and `Terminate` return on two threads, so the order of the lines is set here.
    while (!answered.load()) {
        usleep(1000);
    }
    std::puts(early ? "terminated early" : "terminated");
    std::fflush(stdout);
    ended.fetch_add(1);
    return nullptr;
}

int main(int argc, char **argv) {
    int enders = argc > 1 ? std::atoi(argv[1]) : 1;
    bool again = argc > 2 && std::strcmp(argv[2], "again") == 0;
    bool check = argc > 2 && std::strcmp(argv[2], "check") == 0;
    bool attached = argc > 2 && std::strcmp(argv[2], "attached") == 0;
    if (enders < 1 || enders > 4) {
        std::puts("usage: hostended [enders [again|check|attached]]");
        return 2;
    }
    if (!RexxCreateInterpreter(&instance, &root, nullptr)) {
        std::puts("no instance");
        return 1;
    }
    const char *source = attached ? "return 7" : "call SysSleep 1; return 7";
    RexxRoutineObject routine = root->NewRoutine("r", source, std::strlen(source));
    if (routine == nullptr) {
        std::puts("no routine");
        return 1;
    }
    pthread_t reaching;
    if (attached) {
        root->RegisterLibrary("Ended", &package);
    }
    slept = std::chrono::steady_clock::now() + std::chrono::seconds(attached ? 0 : 1);
    pthread_t threads[4];
    for (int at = 0; at < enders; at++) {
        pthread_create(&threads[at], nullptr, ender, nullptr);
    }
    RexxObjectPtr answer = root->CallRoutine(routine, NULLOBJECT);
    std::printf("answered %s\n", answer != nullptr ? "an object" : "nothing");
    std::fflush(stdout);
    answered.store(true);
    if (attached) {
        pthread_create(&reaching, nullptr, reacher, nullptr);
    }
    bool refused = false;
    if (check) {
        do {
            root->CheckCondition();
            refused |= root->NewStringFromAsciiz("x") == nullptr;
        } while (ended.load() < enders);
    }
    for (int at = 0; at < enders; at++) {
        pthread_join(threads[at], nullptr);
    }
    if (attached) {
        pthread_join(reaching, nullptr);
    }
    std::puts("end");
    if (refused) {
        std::puts("refused");
    }
    if (again) {
        RexxRoutineObject later = root->NewRoutine("s", source, std::strlen(source));
        std::printf("again %s\n", later != nullptr ? "a routine" : "nothing");
    }
    return 0;
}
