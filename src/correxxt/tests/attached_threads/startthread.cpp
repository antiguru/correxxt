// A host whose exit handlers and registered functions look at the thread they run on, as one that
// keeps its state for each thread does.
//
// Usage: startthread. Runs each program below through RexxStart, and prints what it says, after
// whether the handler of the SAY exit runs on the thread that called RexxStart.
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>
#include "oorexxapi.h"

static thread_local bool calls_start = false;

static const char *here() { return calls_start ? "caller" : "other"; }

static void answer(PRXSTRING result, const char *text)
{
    strcpy(result->strptr, text);
    result->strlength = strlen(text);
}

static int REXXENTRY say_exit(int, int subfunction, PEXIT block)
{
    if (subfunction != RXSIOSAY)
    {
        return RXEXIT_NOT_HANDLED;
    }
    printf("%s: %s\n", here(), ((RXSIOSAY_PARM *)block)->rxsio_string.strptr);
    fflush(stdout);
    return RXEXIT_HANDLED;
}

// The initialization and termination exits, which run in the main program alone.
static int REXXENTRY other_exit(int code, int, PEXIT)
{
    printf("%s: exit %d\n", here(), code);
    fflush(stdout);
    return RXEXIT_NOT_HANDLED;
}

// Blocks for longer than a scheduling slice, so that the other activities run meanwhile.
static size_t REXXENTRY nap(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING result)
{
    std::this_thread::sleep_for(std::chrono::milliseconds(60));
    answer(result, here());
    return 0;
}

// Sets a variable of its caller's through the interpreter that it calls back.
static size_t REXXENTRY set(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING result)
{
    SHVBLOCK block = {};
    block.shvcode = RXSHV_SYSET;
    MAKERXSTRING(block.shvname, (char *)"FROMHOST", 8);
    MAKERXSTRING(block.shvvalue, (char *)"set", 3);
    RexxVariablePool(&block);
    answer(result, here());
    return 0;
}

static void start(const char *text)
{
    RXSYSEXIT exits[] = {
        {"SAYEXIT", RXSIO}, {"OTHEREXIT", RXINI}, {"OTHEREXIT", RXTER}, {NULL, RXENDLST}};
    RXSTRING source[2] = {}, result = {};
    MAKERXSTRING(source[0], (char *)text, strlen(text));
    short code = 0;
    int status = RexxStart(0, NULL, "program", source, "HOST", RXCOMMAND, exits, &code, &result);
    if (source[1].strptr != NULL)
    {
        RexxFreeMemory(source[1].strptr);
    }
    printf("status %d\n", status);
    fflush(stdout);
}

static size_t REXXENTRY nested(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING result)
{
    start("say 'nested' nap()");
    answer(result, here());
    return 0;
}

static int REXXENTRY command(PCONSTRXSTRING text, unsigned short *, PRXSTRING)
{
    printf("%s: command %s\n", here(), text->strptr);
    fflush(stdout);
    return 0;
}

int main()
{
    calls_start = true;
    RexxRegisterExitExe("SAYEXIT", (REXXPFN)say_exit, NULL);
    RexxRegisterExitExe("OTHEREXIT", (REXXPFN)other_exit, NULL);
    RexxRegisterFunctionExe("NAP", (REXXPFN)nap);
    RexxRegisterFunctionExe("SET", (REXXPFN)set);
    RexxRegisterFunctionExe("NESTED", (REXXPFN)nested);
    RexxRegisterSubcomExe("HOST", (REXXPFN)command, NULL);

    start("say 'main' nap(); say set() fromhost; 'run'; say nested()");
    // Each activity blocks in the host's function while the other is ready.
    start("o = .t~new; o~work; do 3; say 'main' nap(); end; say 'main ends'\n"
          "::class t\n::method work unguarded\n"
          "reply\ndo 3; n = nap(); end; call syssleep 1; say 'activity' n");
    // The main program waits for the others in a message's result, a guard lock and a sleep.
    start("o = .t~new; say o~start('work')~result; say 'result' nap(); o~hold; say o~held\n"
          "say 'lock' nap(); m = o~start('work'); call syssleep .02; say 'sleep' nap(); m~wait\n"
          "::class t\n::method work unguarded\ndo 3; n = nap(); end; return 'worked' n\n"
          "::method hold\nreply\ncall nap\n::method held\nreturn 'held' nap()");
    start("a = .array~of(2, 1)~sortWith(.c~new); interpret \"say a[1] nap()\"\n"
          "::class c\n::method compare\nuse arg x, y; say 'compare' nap(); return x - y");
    return 0;
}
