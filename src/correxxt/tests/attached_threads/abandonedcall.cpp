// A host whose function is still running in a started activity when the program is refused.
//
// Usage: abandonedcall. Prints what RexxStart answers, lets the call go on only then, and prints
// how the call ended. A second program runs after it.
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <mutex>
#include "oorexxapi.h"

static std::mutex lock;
static std::condition_variable changed;
static bool inside = false, released = false, ended = false;

static size_t REXXENTRY held(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING result)
{
    std::unique_lock<std::mutex> own(lock);
    inside = true;
    changed.notify_all();
    bool freed = changed.wait_for(own, std::chrono::seconds(20), [] { return released; });
    printf("the call %s\n", freed ? "ends once the host lets it" : "was waited for");
    ended = true;
    changed.notify_all();
    result->strlength = 0;
    return 0;
}

// Waits until the other activity is in the call.
static size_t REXXENTRY entered(const char *, size_t, PCONSTRXSTRING, const char *, PRXSTRING result)
{
    std::unique_lock<std::mutex> own(lock);
    changed.wait(own, [] { return inside; });
    result->strlength = 0;
    return 0;
}

static void start(const char *text)
{
    RXSTRING source[2] = {}, result = {};
    MAKERXSTRING(source[0], (char *)text, strlen(text));
    short code = 0;
    int status = RexxStart(0, NULL, "program", source, "CMD", RXCOMMAND, NULL, &code, &result);
    if (source[1].strptr != NULL)
    {
        RexxFreeMemory(source[1].strptr);
    }
    printf("status %d\n", status);
    fflush(stdout);
}

int main()
{
    RexxRegisterFunctionExe("HELD", (REXXPFN)held);
    RexxRegisterFunctionExe("ENTERED", (REXXPFN)entered);
    start("m = .t~new~start('work'); call entered; x = .local~sendWith('ZZZ=', .array~new(1))\n"
          "::class t\n::method work\ncall held");
    {
        std::unique_lock<std::mutex> own(lock);
        released = true;
        changed.notify_all();
        changed.wait(own, [] { return ended; });
    }
    start("say 'the next program runs'");
    return 0;
}
