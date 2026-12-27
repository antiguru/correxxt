// RexxSetHalt or RexxSetTrace naming a thread of a program with more than one activity. The first
// argument is the program; the second says which thread another thread of the driver names: the one
// that called RexxStart (0), or one a native function noted (1 and 2), or none (-1), where the
// program calls ASKHERE; the third is what is asked of it, "read" being a halt while a LINEIN of
// the standard input waits for the rest of a line, and the fourth how many notes come before. Its
// standard output is the oracle's, line for line.
#include <atomic>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <pthread.h>
#include <sys/ioctl.h>
#define INCL_REXXSAA
#include <rexx.h>

static pthread_t named[3];
static std::atomic<int> noted;
static std::atomic<bool> asked;
static int which, notes;
static bool trace, reads;
// The standard input of a "read": a line whose end comes after the request.
static int line[2];

static size_t answer(PRXSTRING ret, int value)
{
    ret->strlength = snprintf(ret->strptr, RXAUTOBUFLEN, "%d", value);
    return 0;
}

// HERE(n): notes the thread it runs on as n.
static size_t Here(const char *, size_t, PCONSTRXSTRING args, const char *, PRXSTRING ret)
{
    named[atoi(args[0].strptr)] = pthread_self();
    noted++;
    return answer(ret, 0);
}

// NOTED(): how many threads have been noted.
static size_t Noted(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING ret)
{
    return answer(ret, noted);
}

// HOLD(n): as HERE, and returns once the request has been made.
static size_t Hold(const char *, size_t, PCONSTRXSTRING args, const char *, PRXSTRING ret)
{
    Here(NULL, 1, args, NULL, ret);
    while (!asked)
    {
        usleep(1000);
    }
    return 0;
}

static int ask(pthread_t thread)
{
    return trace ? RexxSetTrace(getpid(), (thread_id_t)thread)
                 : RexxSetHalt(getpid(), (thread_id_t)thread);
}

// ASKHERE(): asks it of the thread it runs on, and answers what that answers.
static size_t AskHere(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING ret)
{
    return answer(ret, ask(pthread_self()));
}

// NESTED(source): runs source with RexxStart, and answers its result.
static size_t Nested(const char *, size_t, PCONSTRXSTRING args, const char *, PRXSTRING ret)
{
    RXSTRING source[2] = {{args[0].strlength, (char *)args[0].strptr}, {0, NULL}};
    RXSTRING result = {0, NULL};
    short rc = 0;
    RexxStart(0, NULL, "nested", source, NULL, RXFUNCTION, NULL, &rc, &result);
    ret->strlength = result.strlength;
    memcpy(ret->strptr, result.strptr, result.strlength);
    RexxFreeMemory(result.strptr);
    return 0;
}

static void send(const char *text)
{
    if (write(line[1], text, strlen(text)) != (ssize_t)strlen(text))
    {
        printf("nothing written\n");
    }
}

static void *asker(void *)
{
    while (noted < notes)
    {
        usleep(1000);
    }
    usleep(50000);
    if (reads)
    {
        // The start of the line is gone once the LINEIN has taken it.
        send("a ");
        int left = 1;
        while (ioctl(line[0], FIONREAD, &left) == 0 && left > 0)
        {
            usleep(1000);
        }
    }
    printf("asked=%d\n", ask(named[which]));
    asked = true;
    if (reads)
    {
        usleep(100000);
        send("line\n");
    }
    return NULL;
}

int main(int, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    alarm(60);
    which = atoi(argv[2]);
    notes = atoi(argv[4]);
    trace = strcmp(argv[3], "trace") == 0;
    reads = strcmp(argv[3], "read") == 0;
    named[0] = pthread_self();
    RexxRegisterFunctionExe("HERE", (REXXPFN)Here);
    RexxRegisterFunctionExe("NOTED", (REXXPFN)Noted);
    RexxRegisterFunctionExe("HOLD", (REXXPFN)Hold);
    RexxRegisterFunctionExe("ASKHERE", (REXXPFN)AskHere);
    RexxRegisterFunctionExe("NESTED", (REXXPFN)Nested);
    if (reads && (pipe(line) != 0 || dup2(line[0], 0) != 0))
    {
        printf("no pipe\n");
        return 1;
    }
    pthread_t thread;
    if (which >= 0)
    {
        pthread_create(&thread, NULL, asker, NULL);
    }
    RXSTRING result = {0, NULL};
    short rc = 0;
    RexxStart(0, NULL, argv[1], NULL, NULL, RXFUNCTION, NULL, &rc, &result);
    if (which >= 0)
    {
        pthread_join(thread, NULL);
    }
    printf("%.*s\n", (int)result.strlength, result.strptr ? result.strptr : "");
    return 0;
}
