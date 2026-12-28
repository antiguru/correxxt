// An embedding host whose instance is ended from other threads while the thread that created it
// runs Rexx code through the instance's own thread context.
//
// Usage: hostended [enders [again|check]]
//
// The host creates an instance and starts `enders` threads, one by default, that each wait 300 ms
// and call `Terminate`. The creating thread meanwhile calls, through the root context, a routine
// that sleeps a second and returns 7; once the call has answered it prints whether it answered an
// object. Each thread prints when its `Terminate` has returned, and the creating thread prints
// `end` once they have ended. With `again`, the creating thread then asks the root context for a
// routine once more and prints whether it got one. With `check`, the creating thread calls
// `CheckCondition` and `NewStringFromAsciiz` through the root context from the moment the call has
// answered until every `Terminate` has returned, at least once, and prints `refused` once it has
// ended if any string was refused.
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <pthread.h>
#include <unistd.h>
#include "oorexxapi.h"

static RexxInstance *instance;
static std::atomic<int> ended{0};

static void *ender(void *) {
    usleep(300000);
    instance->Terminate();
    std::puts("terminated");
    std::fflush(stdout);
    ended.fetch_add(1);
    return nullptr;
}

int main(int argc, char **argv) {
    int enders = argc > 1 ? std::atoi(argv[1]) : 1;
    bool again = argc > 2 && std::strcmp(argv[2], "again") == 0;
    bool check = argc > 2 && std::strcmp(argv[2], "check") == 0;
    if (enders < 1 || enders > 4) {
        std::puts("usage: hostended [enders [again|check]]");
        return 2;
    }
    RexxThreadContext *root;
    if (!RexxCreateInterpreter(&instance, &root, nullptr)) {
        std::puts("no instance");
        return 1;
    }
    const char *source = "call SysSleep 1; return 7";
    RexxRoutineObject routine = root->NewRoutine("r", source, std::strlen(source));
    if (routine == nullptr) {
        std::puts("no routine");
        return 1;
    }
    pthread_t threads[4];
    for (int at = 0; at < enders; at++) {
        pthread_create(&threads[at], nullptr, ender, nullptr);
    }
    RexxObjectPtr answer = root->CallRoutine(routine, NULLOBJECT);
    std::printf("answered %s\n", answer != nullptr ? "an object" : "nothing");
    std::fflush(stdout);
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
