// An embedding host whose instance is ended from another thread while the thread that created it
// runs Rexx code through the instance's own thread context.
//
// Usage: hostended
//
// The host creates an instance and starts a thread that waits 300 ms and calls `Terminate`. The
// creating thread meanwhile calls, through the root context, a routine that sleeps a second and
// returns 7; once the call has answered it prints whether it answered an object. The thread prints
// when `Terminate` has returned, and the creating thread prints `end` once that thread has ended.
#include <cstdio>
#include <cstring>
#include <pthread.h>
#include <unistd.h>
#include "oorexxapi.h"

static RexxInstance *instance;

static void *ender(void *) {
    usleep(300000);
    instance->Terminate();
    std::puts("terminated");
    std::fflush(stdout);
    return nullptr;
}

int main() {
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
    pthread_t thread;
    pthread_create(&thread, nullptr, ender, nullptr);
    RexxObjectPtr answer = root->CallRoutine(routine, NULLOBJECT);
    std::printf("answered %s\n", answer != nullptr ? "an object" : "nothing");
    std::fflush(stdout);
    pthread_join(thread, nullptr);
    std::puts("end");
    return 0;
}
