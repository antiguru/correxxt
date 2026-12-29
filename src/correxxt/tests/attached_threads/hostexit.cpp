// An embedding host whose attached threads detach from a destructor that runs as each thread ends.
//
// `hostexit HOW ORDER WHAT`: HOW is `key`, a `pthread_key_create` destructor, or `local`, the
// destructor of a `thread_local` object. ORDER `early` makes the key before the instance, or the
// object before the thread attaches, and `late` after. WHAT `call` makes a call through the context
// there before it detaches, and `detach` only detaches.
#include <cstdio>
#include <cstring>
#include <pthread.h>
#include <thread>
#include "oorexxapi.h"

static RexxInstance *instance;
static pthread_key_t key;
static bool keyed_mode;
static bool early;
static bool call;

static void detach(RexxThreadContext *context)
{
    if (call) {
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
    // An object made before the thread attaches has its destructor run after the library's own.
    if (!keyed_mode && early) {
        detacher.context = nullptr;
    }
    RexxThreadContext *context;
    if (!instance->AttachThread(&context)) {
        printf("no attach\n");
        return;
    }
    context->String("a string of the attached thread");
    if (keyed_mode) {
        pthread_setspecific(key, context);
    } else {
        detacher.context = context;
    }
}

int main(int argc, char *argv[])
{
    keyed_mode = argc > 1 && strcmp(argv[1], "key") == 0;
    early = argc > 2 && strcmp(argv[2], "early") == 0;
    call = argc > 3 && strcmp(argv[3], "call") == 0;
    if (keyed_mode && early) {
        pthread_key_create(&key, keyed);
    }
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL)) {
        return 9;
    }
    if (keyed_mode && !early) {
        pthread_key_create(&key, keyed);
    }
    for (int i = 0; i < 3; i++) {
        std::thread(body).join();
    }
    printf("joined\n");
    instance->Terminate();
    printf("terminated\n");
    return 0;
}
