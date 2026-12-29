// An embedding host whose attached thread reads, still attached, the address `StringData` gave it
// once another thread has terminated the instance, and then detaches.
#include <condition_variable>
#include <cstdio>
#include <mutex>
#include <thread>
#include "oorexxapi.h"

static RexxInstance *instance;
static std::mutex lock;
static std::condition_variable changed;
static int step = 0;

static void wait_for(int at)
{
    std::unique_lock<std::mutex> held(lock);
    changed.wait(held, [at] { return step >= at; });
}

static void reach(int at)
{
    {
        std::lock_guard<std::mutex> held(lock);
        step = at;
    }
    changed.notify_all();
}

int main()
{
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL)) {
        return 9;
    }
    std::thread worker([] {
        RexxThreadContext *attached;
        instance->AttachThread(&attached);
        RexxStringObject string =
            attached->String("the string an attached thread holds, long enough for the heap");
        CSTRING data = attached->StringData(string);
        printf("before: %s\n", data);
        reach(1);
        wait_for(2);
        printf("after: %s\n", data);
        attached->DetachThread();
    });
    wait_for(1);
    instance->Terminate();
    reach(2);
    worker.join();
    return 0;
}
