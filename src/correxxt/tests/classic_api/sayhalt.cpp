// A SAY that waits for room in a full pipe, in a host whose own thread takes the halting signal.
// The driver puts a pipe that nobody reads on its standard output, runs the program in its first
// argument with RexxStart, and sends SIGINT after half a second to the thread its second
// argument names: `host`, an idle thread of its own that leaves the signal unblocked, or
// `caller`, the thread that called RexxStart; `sethalt` instead halts the program with RexxSetHalt
// from another thread, as native code can. With a third argument `own`, the host first
// installs a handler of its own for the signal that breaks off a waiting write (SIGRTMIN+3, or
// SIGURG on Apple's hosts), and `restart` installs it with SA_RESTART; `none` installs nothing.
// `error` installs nothing either and puts the pipe on the standard error too.
// With a fourth argument
// `full`, the pipe is filled before the program runs, so the SAY's write has written nothing
// when the signal comes. What the program answered, and whether the host's handler ran, go to the
// driver's own standard output.
// An alarm ends a driver whose SAY still waits after four seconds.
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#define INCL_REXXSAA
#include <rexx.h>

static pthread_t target;
static int native = 0;
static volatile sig_atomic_t taken = 0;

static void own(int)
{
    taken = taken + 1;
}

static void *idle(void *)
{
    for (;;)
    {
        pause();
    }
    return NULL;
}

static void *halter(void *)
{
    usleep(500000);
    if (native)
    {
        RexxSetHalt(getpid(), (thread_id_t)target);
    }
    else
    {
        pthread_kill(target, SIGINT);
    }
    return NULL;
}

int main(int argc, char **argv)
{
    if (argc < 3)
    {
        return 2;
    }
#ifdef __APPLE__
    int breaking = SIGURG;
#else
    int breaking = SIGRTMIN + 3;
#endif
    if (argc > 3 && (strcmp(argv[3], "own") == 0 || strcmp(argv[3], "restart") == 0))
    {
        struct sigaction action;
        memset(&action, 0, sizeof action);
        action.sa_handler = own;
        action.sa_flags = strcmp(argv[3], "restart") == 0 ? SA_RESTART : 0;
        sigaction(breaking, &action, NULL);
    }
    alarm(4);
    int report = dup(1);
    int full[2];
    if (report < 0 || pipe(full) != 0 || dup2(full[1], 1) < 0)
    {
        return 2;
    }
    if (argc > 3 && strcmp(argv[3], "error") == 0 && dup2(full[1], 2) < 0)
    {
        return 2;
    }
    if (argc > 4 && strcmp(argv[4], "full") == 0)
    {
        int flags = fcntl(full[1], F_GETFL);
        fcntl(full[1], F_SETFL, flags | O_NONBLOCK);
        char filler[512];
        memset(filler, 'f', sizeof filler);
        while (write(full[1], filler, sizeof filler) > 0 || errno == EINTR)
        {
        }
        while (write(full[1], filler, 1) > 0 || errno == EINTR)
        {
        }
        fcntl(full[1], F_SETFL, flags);
    }
    pthread_t host;
    pthread_create(&host, NULL, idle, NULL);
    native = strcmp(argv[2], "sethalt") == 0;
    target = strcmp(argv[2], "host") == 0 ? host : pthread_self();
    pthread_t sender;
    pthread_create(&sender, NULL, halter, NULL);
    char buffer[256];
    RXSTRING result;
    result.strptr = buffer;
    result.strlength = sizeof buffer;
    short rc = 0;
    RexxStart(0, NULL, argv[1], NULL, NULL, RXCOMMAND, NULL, &rc, &result);
    pthread_join(sender, NULL);
    struct sigaction now;
    sigaction(breaking, NULL, &now);
    dprintf(report, "%.*s, own handler %s%s\n", (int)result.strlength, result.strptr,
            now.sa_handler == own ? "kept" : "not set", taken > 0 ? ", taken" : "");
    return 0;
}
