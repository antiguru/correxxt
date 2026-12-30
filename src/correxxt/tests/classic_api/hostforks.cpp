// A host that forks while its second thread is in the interpreter, and whose children run a program
// too. The argument says what the second thread does meanwhile:
//
// * `programs`: one program after the other. A child's program reads a queue of the service, calls a
//   function that the host registered before the fork, sleeps, and starts a message that sleeps.
// * `commands`, `hashes`: programs that run a command, or make a password hash, as a child's does.
// * `output`, `input`: one program that waits as it writes standard output, or reads standard input.
//   A child does the same with a standard stream of its own.
// * `first`: the first program of the process, which the fork comes ever later in. Each child is one
//   of a new host.
//
// The host stops at the first child that doesn't answer in time, and prints how many did.
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <initializer_list>
#include <string>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>
#include "rexx.h"

static size_t REXXENTRY named(CONSTANT_STRING, size_t, PRXSTRING, CONSTANT_STRING, PRXSTRING result)
{
    result->strlength = snprintf(result->strptr, result->strlength, "%s", "named");
    return 0;
}

struct Program
{
    const char *source;
    const char *expected;
};

static bool answers(Program run)
{
    RXSTRING program[2];
    MAKERXSTRING(program[0], const_cast<char *>(run.source), strlen(run.source));
    MAKERXSTRING(program[1], NULL, 0);
    char buffer[64];
    RXSTRING result;
    MAKERXSTRING(result, buffer, sizeof buffer);
    short code = 0;
    return RexxStart(0, NULL, "forked", program, "SYSTEM", RXFUNCTION, NULL, &code, &result) == 0 &&
           result.strlength == strlen(run.expected) &&
           memcmp(result.strptr, run.expected, result.strlength) == 0;
}

static const Program nothing = {"return 1", "1"};
static const Program all = {"queue = rxqueue('create')\n"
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
                            "queued named rested"};
static const Program command = {"address system 'true'\nreturn rc", "0"};
// With a PATH of the program's own the command starts by another way.
static const Program command_on_path = {"call value 'PATH', value('PATH', , 'ENVIRONMENT') || ':/', 'ENVIRONMENT'\n"
                                        "address path 'true'\n"
                                        "return rc\n",
                                        "0"};
static const Program hash = {"return SysCrypt('abc', 'ab')\n::requires 'rxunixsys' LIBRARY\n",
                             "abFZSxKKdq5s6"};
// Makes hashes nearly all the time, so that most forks come during one.
static const Program hashes = {"do 1000; hash = SysCrypt('abc', 'ab'); end; return hash\n"
                               "::requires 'rxunixsys' LIBRARY\n",
                               "abFZSxKKdq5s6"};
static const Program writer = {"call charout , copies('x', 1000000)\nreturn 1", "1"};
static const Program reader = {"return linein()", "read"};
static const Program first = {"list = .array~of(3, 1, 2)~sort\n"
                              "table = .directory~new~~put(list, 'A')\n"
                              "return table~a~makeString('L', ' ') words(date()) .dateTime~new~class~id\n",
                              "1 2 3 3 DateTime"};

// Whether a child of this process answers in time.
template <typename Run> static bool child_answers(Run run)
{
    pid_t child = fork();
    if (child == 0)
    {
        alarm(10);
        _exit(run() ? 0 : 1);
    }
    int status = 1;
    waitpid(child, &status, 0);
    return status == 0;
}

// Forks `most` children while another thread runs `beside`, one run after the other.
static int beside(int most, std::initializer_list<Program> programs, Program forked)
{
    for (Program program : programs)
    {
        if (!answers(program))
        {
            printf("the host's own program failed\n");
            return 0;
        }
    }
    std::atomic<bool> over{false};
    std::thread running([&] {
        while (!over)
        {
            for (Program program : programs)
            {
                answers(program);
            }
        }
    });
    int answered = 0;
    while (answered < most && child_answers([&] { return answers(forked); }))
    {
        answered++;
    }
    over = true;
    running.join();
    return answered;
}

// Forks a child while another thread's program waits for the other end of a pipe that is the
// standard stream `descriptor`.
static int waiting(int descriptor, Program program)
{
    int parents[2], ours[2];
    int console = dup(1);
    if (pipe(parents) != 0 || pipe(ours) != 0)
    {
        return 0;
    }
    dup2(parents[descriptor], descriptor);
    std::thread running([&] { answers(program); });
    usleep(300000);
    bool answered = child_answers([&] {
        dup2(descriptor == 0 ? ours[0] : open("/dev/null", O_WRONLY), descriptor);
        return descriptor == 1 || write(ours[1], "read\n", 5) == 5 ? answers(program) : false;
    });
    // Ends the parent's own wait.
    if (descriptor == 0)
    {
        answered = write(parents[1], "read\n", 5) == 5 && answered;
    }
    else
    {
        static char taken[65536];
        for (size_t left = 1000000; left > 0;)
        {
            left -= read(parents[0], taken, sizeof taken);
        }
    }
    running.join();
    dup2(console, 1);
    return answered;
}

// Forks a child while the end of another thread's program flushes C's streams, one of which has
// more to write than its slow reader has room for.
static bool flushing()
{
    int ends[2];
    if (!answers(nothing) || pipe(ends) != 0)
    {
        return false;
    }
    FILE *slow = fdopen(ends[1], "w");
    static char held[200000];
    setvbuf(slow, held, _IOFBF, sizeof held);
    for (size_t written = 0; written < sizeof held - 1; written++)
    {
        putc('x', slow);
    }
    std::thread reading([&] {
        usleep(300000);
        static char taken[65536];
        while (read(ends[0], taken, sizeof taken) > 0)
        {
        }
    });
    std::thread running([] { answers(nothing); });
    usleep(100000);
    bool answered = child_answers([] { return answers(nothing); });
    running.join();
    fclose(slow);
    reading.join();
    return answered;
}

int main(int, char **arguments)
{
    std::string mode = arguments[1];
    int answered = 0;
    if (mode == "programs")
    {
        RexxRegisterFunctionExe("named", reinterpret_cast<REXXPFN>(named));
        answered = answers(all) ? beside(100, {nothing}, all) : 0;
    }
    else if (mode == "commands")
    {
        answered = beside(50, {command, command_on_path}, command);
    }
    else if (mode == "hashes")
    {
        answered = beside(50, {hashes}, hash);
    }
    else if (mode == "output")
    {
        answered = waiting(1, writer);
    }
    else if (mode == "input")
    {
        answered = waiting(0, reader);
    }
    else if (mode == "flush")
    {
        answered = flushing();
    }
    else if (mode == "first")
    {
        int step = atoi(arguments[2]);
        while (answered < 100 && child_answers([&] {
                   std::thread running([] { answers(first); });
                   usleep(answered * step);
                   bool forked = child_answers([] { return answers(first); });
                   running.join();
                   return forked;
               }))
        {
            answered++;
        }
    }
    printf("%d answered\n", answered);
    return 0;
}
