// An embedding host whose attached threads detach from a destructor that runs as each thread ends.
//
// `key` detaches in a `pthread_key_create` destructor, `local` in the destructor of a `thread_local`
// object, and `call` makes a call through the context there before it detaches.
#include <cstdio>
#include <cstring>
#include <pthread.h>
#include <thread>
#include "oorexxapi.h"

static RexxInstance *instance;
static pthread_key_t key;
static const char *mode;

static void detach(RexxThreadContext *context)
{
    if (strcmp(mode, "call") == 0) {
        RexxObjectPtr number = context->WholeNumber((wholenumber_t)5);
        printf("call %s\n", number == NULLOBJECT ? "none" : "made");
    }
    context->DetachThread();
    printf("detached\n");
    fflush(stdout);
}

static void keyed(void *context)
{
    detach((RexxThreadContext *)context);
}

struct Detacher {
    RexxThreadContext *context = nullptr;
    ~Detacher()
    {
        if (context != nullptr) {
            detach(context);
        }
    }
};

static thread_local Detacher detacher;

static void body()
{
    // Made before the thread attaches, so that its destructor runs after the library's own.
    if (strcmp(mode, "key") != 0) {
        detacher.context = nullptr;
    }
    RexxThreadContext *context;
    if (!instance->AttachThread(&context)) {
        printf("no attach\n");
        return;
    }
    context->String("a string of the attached thread");
    if (strcmp(mode, "key") == 0) {
        pthread_setspecific(key, context);
    } else {
        detacher.context = context;
    }
}

int main(int argc, char *argv[])
{
    mode = argc > 1 ? argv[1] : "key";
    pthread_key_create(&key, keyed);
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL)) {
        return 9;
    }
    for (int i = 0; i < 3; i++) {
        std::thread(body).join();
    }
    printf("joined\n");
    instance->Terminate();
    printf("terminated\n");
    return 0;
}
