// An embedding host that creates and terminates instances one after the other, while another one
// lives.
//
// It prints whether its memory stayed level once the first 600 instances had ended, and by how
// much it grew if not. A thread stays attached to the first of them meanwhile, and detaches at
// the end.
#include <condition_variable>
#include <cstdio>
#include <mutex>
#include <thread>
#include "oorexxapi.h"

static long resident_kib()
{
    long size = 0, pages = 0;
    FILE *file = fopen("/proc/self/statm", "r");
    if (fscanf(file, "%ld %ld", &size, &pages) != 2)
    {
        pages = 0;
    }
    fclose(file);
    return pages * 4;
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
            before = resident_kib();
        }
        create()->Terminate();
    }
    long grown = resident_kib() - before;
    reach(2);
    attached.join();
    lives->Terminate();
    if (grown < 1024)
    {
        printf("level\n");
    }
    else
    {
        printf("grown by %ld KiB\n", grown);
    }
    return 0;
}
