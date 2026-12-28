// A host whose second thread runs one program after the other while the first forks 100 times. Each
// child runs a program that reads a queue of the service, calls a function that the host registered
// before the fork, sleeps, and starts a message that sleeps. The host stops at the first child that
// doesn't answer in time, and prints how many did.
#include <atomic>
#include <cstdio>
#include <cstring>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>
#include "rexx.h"

static size_t REXXENTRY named(CONSTANT_STRING, size_t, PRXSTRING, CONSTANT_STRING, PRXSTRING result)
{
    result->strlength = sprintf(result->strptr, "%s", "named");
    return 0;
}

static bool answers(const char *source, const char *expected)
{
    RXSTRING program[2];
    MAKERXSTRING(program[0], const_cast<char *>(source), strlen(source));
    MAKERXSTRING(program[1], NULL, 0);
    char buffer[64];
    RXSTRING result;
    MAKERXSTRING(result, buffer, sizeof buffer);
    short code = 0;
    return RexxStart(0, NULL, "forked", program, "SYSTEM", RXFUNCTION, NULL, &code, &result) == 0 &&
           result.strlength == strlen(expected) &&
           memcmp(result.strptr, expected, result.strlength) == 0;
}

static bool all_answer()
{
    return answers("queue = rxqueue('create')\n"
                   "call rxqueue 'set', queue\n"
                   "push 'queued'\n"
                   "parse pull line\n"
                   "call rxqueue 'delete', queue\n"
                   "call SysSleep 0.01\n"
                   "message = .sleeper~new~start('nap')\n"
                   "return line named() message~result\n"
                   "::class sleeper\n"
                   "::method nap\n"
                   "call SysSleep 0.01\n"
                   "return 'rested'\n",
                   "queued named rested");
}

int main()
{
    RexxRegisterFunctionExe("named", reinterpret_cast<REXXPFN>(named));
    if (!all_answer())
    {
        printf("the host's own program failed\n");
        return 1;
    }
    std::atomic<bool> over{false};
    std::thread running([&] {
        while (!over)
        {
            answers("return 1", "1");
        }
    });
    int answered = 0;
    for (int status = 0; status == 0 && answered < 100; answered += status == 0)
    {
        pid_t child = fork();
        if (child == 0)
        {
            alarm(10);
            _exit(all_answer() ? 0 : 1);
        }
        waitpid(child, &status, 0);
    }
    over = true;
    running.join();
    printf("%d of 100\n", answered);
    return 0;
}
