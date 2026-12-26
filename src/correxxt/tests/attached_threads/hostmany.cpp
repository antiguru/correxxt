// An embedding host that creates and terminates instances one after the other, while another one
// lives.
//
// It prints whether its memory stayed level once the first 600 instances had ended, and by how
// much it grew if not. A thread stays attached to the first of them meanwhile, and detaches at
// the end.
#include <condition_variable>
#include <cstdio>
#include <malloc.h>
#include <mutex>
#include <thread>
#include "oorexxapi.h"

// What the program holds of the heap. The resident size also counts what the allocator has not given
// back, which varies by more than what 1,000 instances may leave.
static long heap_kib()
{
    return (long)(mallinfo2().uordblks / 1024);
}

static std::mutex mutex;
static std::condition_variable changed;
static int step = 0;

static void reach(int next)
{
    std::lock_guard<std::mutex> lock(mutex);
    step = next;
    changed.notify_all();
}

static void await(int wanted)
{
    std::unique_lock<std::mutex> lock(mutex);
    changed.wait(lock, [wanted] { return step >= wanted; });
}

static RexxInstance *create()
{
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    RexxCreateInterpreter(&instance, &context, NULL);
    return instance;
}

int main()
{
    RexxInstance *lives = create();
    RexxInstance *first = create();
    std::thread attached([first] {
        RexxThreadContext *context = NULL;
        printf("attached %d\n", (int)first->AttachThread(&context));
        reach(1);
        await(2);
        printf("sent %s\n", context->String("a") == NULLOBJECT ? "nothing" : "a string");
        context->DetachThread();
    });
    await(1);
    first->Terminate();
    long before = 0;
    for (int ended = 1; ended <= 1600; ended++)
    {
        if (ended == 600)
        {
            before = heap_kib();
        }
        create()->Terminate();
    }
    long grown = heap_kib() - before;
    reach(2);
    attached.join();
    lives->Terminate();
    if (grown < 512)
    {
        printf("level\n");
    }
    else
    {
        printf("grown by %ld KiB\n", grown);
    }
    return 0;
}
