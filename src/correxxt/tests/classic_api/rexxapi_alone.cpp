// Every function of librexxapi, called from a program that links that library and not librexx.
// Each line shows the return code and what the call left in its output parameters, so an argument
// that does not get through shows. Its output is the oracle's, line for line.
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <rexx.h>

// Exported by both engines, with no declaration in rexx.h.
extern "C" RexxReturnCode RexxLoadSubcom(CSTRING, CSTRING);
extern "C" RexxReturnCode RexxCreateSessionQueue(void);
extern "C" RexxReturnCode RexxDeleteSessionQueue(void);

static size_t function(CSTRING, size_t, CONSTRXSTRING *, CSTRING, RXSTRING *) { return 0; }
static RexxReturnCode subcom(CONSTRXSTRING *, unsigned short *, RXSTRING *) { return 0; }
static int handler(int, int, PEXIT) { return 0; }

static void functions()
{
    printf("function exe %d", RexxRegisterFunctionExe("apifun", (REXXPFN)function));
    printf(" again %d", RexxRegisterFunctionExe("APIFUN", (REXXPFN)function));
    printf(" query %d", RexxQueryFunction("ApiFun"));
    printf(" drop %d", RexxDeregisterFunction("apifun"));
    printf(" query %d\n", RexxQueryFunction("apifun"));
    printf("function dll %d", RexxRegisterFunctionDll("apidll", "apilib", "apiproc"));
    printf(" again %d", RexxRegisterFunctionDll("apidll", "apilib", "apiproc"));
    printf(" query %d", RexxQueryFunction("apidll"));
    printf(" library's name %d", RexxQueryFunction("apilib"));
    for (int drops = 0; drops < 3; drops++)
        printf(" drop %d", RexxDeregisterFunction("apidll"));
    printf("\n");
}

typedef RexxReturnCode Query(CSTRING, CSTRING, unsigned short *, char *);

static void query(const char *what, Query *ask, const char *name, const char *library)
{
    unsigned short flag = 77;
    char user[17] = "................";
    int rc = ask(name, library, &flag, user);
    printf("  %s %d flag %d user %s\n", what, rc, flag, user);
}

static void subcoms()
{
    printf("subcom exe %d\n", RexxRegisterSubcomExe("apisub", (REXXPFN)subcom, "0123456789abcdef"));
    query("query", RexxQuerySubcom, "APISUB", NULL);
    printf("  load %d", RexxLoadSubcom("apisub", NULL));
    printf(" drop %d", RexxDeregisterSubcom("apisub", NULL));
    printf(" drop %d\n", RexxDeregisterSubcom("apisub", NULL));
    query("query", RexxQuerySubcom, "apisub", NULL);
    printf("subcom dll %d\n", RexxRegisterSubcomDll("apisub", "apilib", "apiproc",
        "fedcba9876543210", RXSUBCOM_NONDROP));
    query("query", RexxQuerySubcom, "apisub", "apilib");
    query("other library", RexxQuerySubcom, "apisub", "apiproc");
    printf("  load %d", RexxLoadSubcom("apisub", "apilib"));
    printf(" load none %d", RexxLoadSubcom("apinone", "apilib"));
    printf(" drop other library %d", RexxDeregisterSubcom("apisub", "apiproc"));
    printf(" drop %d\n", RexxDeregisterSubcom("apisub", "apilib"));
}

static void exits()
{
    printf("exit exe %d\n", RexxRegisterExitExe("apiexit", (REXXPFN)handler, "ghijklmnopqrstuv"));
    query("query", RexxQueryExit, "APIEXIT", NULL);
    query("as a subcom", RexxQuerySubcom, "apiexit", NULL);
    printf("  drop %d", RexxDeregisterExit("apiexit", NULL));
    printf(" drop %d\n", RexxDeregisterExit("apiexit", NULL));
    printf("exit dll %d\n", RexxRegisterExitDll("apiexit", "apilib", "apiproc",
        "vutsrqponmlkjihg", RXEXIT_DROPPABLE));
    query("query", RexxQueryExit, "apiexit", "apilib");
    query("other library", RexxQueryExit, "apiexit", "apiproc");
    printf("  drop other library %d", RexxDeregisterExit("apiexit", "apiproc"));
    printf(" drop %d\n", RexxDeregisterExit("apiexit", "apilib"));
}

static void position(const char *name)
{
    unsigned short at = 77;
    int rc = RexxQueryMacro(name, &at);
    printf(" %s %d at %d", name, rc, at);
}

static void macros()
{
    printf("macro clear %d", RexxClearMacroSpace());
    printf(" add %d", RexxAddMacro("one", "macro.rex", RXMACRO_SEARCH_BEFORE));
    printf(" %d", RexxAddMacro("two", "macro.rex", RXMACRO_SEARCH_AFTER));
    printf(" no file %d\n ", RexxAddMacro("three", "nothere.rex", RXMACRO_SEARCH_AFTER));
    position("ONE");
    position("two");
    position("three");
    printf("\n  reorder %d", RexxReorderMacro("one", RXMACRO_SEARCH_AFTER));
    printf(" none %d", RexxReorderMacro("three", RXMACRO_SEARCH_AFTER));
    position("one");
    const char *second[] = {"two"};
    printf("\n  save all %d", RexxSaveMacroSpace(0, NULL, "all.mac"));
    printf(" save two %d", RexxSaveMacroSpace(1, second, "two.mac"));
    printf(" drop %d", RexxDropMacro("one"));
    printf(" drop %d\n ", RexxDropMacro("one"));
    position("one");
    position("two");
    printf("\n  clear %d", RexxClearMacroSpace());
    printf(" load two %d\n ", RexxLoadMacroSpace(0, NULL, "two.mac"));
    position("one");
    position("two");
    const char *first[] = {"one"};
    printf("\n  clear %d", RexxClearMacroSpace());
    printf(" load one of all %d\n ", RexxLoadMacroSpace(1, first, "all.mac"));
    position("one");
    position("two");
    printf("\n  load no file %d", RexxLoadMacroSpace(0, NULL, "nothere.mac"));
    printf(" clear %d", RexxClearMacroSpace());
    position("one");
    printf("\n");
}

static void count(const char *queue)
{
    size_t lines = 77;
    int rc = RexxQueryQueue(queue, &lines);
    printf(" query %d lines %zu", rc, lines);
}

static int add(const char *queue, const char *text, size_t order)
{
    CONSTRXSTRING line;
    line.strptr = text;
    line.strlength = strlen(text);
    return RexxAddQueue(queue, &line, order);
}

/// The time of day of `T`, a queue time, is within a minute of now.
template <typename T> static bool recent(const T &then)
{
    time_t seconds = time(NULL);
    struct tm now = *localtime(&seconds);
    long today = now.tm_hour * 3600L + now.tm_min * 60 + now.tm_sec;
    long day = 24 * 3600L;
    long since = (today - (then.hours * 3600L + then.minutes * 60 + then.seconds) + day) % day;
    return since < 60;
}

static void queues()
{
    char name[32] = "";
    size_t flag = 77;
    printf("queue create %d", RexxCreateQueue(name, sizeof name, "apiqueue", &flag));
    printf(" name %s flag %zu", name, flag);
    size_t existed = 77;
    printf(" open %d", RexxOpenQueue("apiqueue", &existed));
    printf(" existed %zu", existed);
    existed = 77;
    printf(" open other %d", RexxOpenQueue("apiother", &existed));
    printf(" existed %zu\n", existed);
    printf("  exists %d", RexxQueueExists("APIQUEUE"));
    printf(" none %d", RexxQueueExists("apinone"));
    printf(" add %d", add("apiqueue", "second", RXQUEUE_FIFO));
    printf(" add %d", add("apiqueue", "third line", RXQUEUE_FIFO));
    printf(" front %d", add("apiqueue", "first", RXQUEUE_LIFO));
    printf(" bad order %d", add("apiqueue", "none", 9));
    count("apiqueue");
    count("apiother");

    char buffer[8] = "";
    RXSTRING line = {sizeof buffer, buffer};
    RexxQueueTime at;
    memset(&at, 0, sizeof at);
    int rc = RexxPullFromQueue("apiqueue", &line, &at, RXQUEUE_NOWAIT);
    printf("\n  pull %d %.*s recent %d", rc, (int)line.strlength, line.strptr, recent(at));
    line.strptr = buffer;
    line.strlength = sizeof buffer;
    REXXDATETIME old;
    memset(&old, 0, sizeof old);
    rc = RexxPullQueue("apiqueue", &line, &old, RXQUEUE_NOWAIT);
    printf(" old pull %d %.*s recent %d valid %d", rc, (int)line.strlength, line.strptr, recent(old),
        (int)old.valid);
    line.strptr = buffer;
    line.strlength = sizeof buffer;
    rc = RexxPullFromQueue("apiqueue", &line, &at, RXQUEUE_NOWAIT);
    printf(" longer %d %.*s new block %d", rc, (int)line.strlength, line.strptr, line.strptr != buffer);
    printf(" free %d", RexxFreeMemory(line.strptr));
    line.strptr = buffer;
    line.strlength = sizeof buffer;
    printf(" empty %d", RexxPullFromQueue("apiqueue", &line, &at, RXQUEUE_NOWAIT));
    printf(" old empty %d", RexxPullQueue("apiqueue", &line, &old, RXQUEUE_NOWAIT));
    printf(" bad wait %d\n", RexxPullFromQueue("apiqueue", &line, &at, 9));

    printf("  add %d", add("apiqueue", "gone", RXQUEUE_FIFO));
    printf(" clear %d", RexxClearQueue("apiqueue"));
    count("apiqueue");
    printf(" delete %d", RexxDeleteQueue("apiqueue"));
    printf(" delete %d", RexxDeleteQueue("apiqueue"));
    printf(" other %d", RexxDeleteQueue("apiother"));
    count("apiqueue");
    printf("\n");
}

static void session()
{
    printf("session create %d", RexxCreateSessionQueue());
    printf(" add %d", add(NULL, "kept", RXQUEUE_FIFO));
    count("SESSION");
    printf(" delete %d", RexxDeleteSessionQueue());
    count(NULL);
    printf("\n");
}

// With an argument, only the session queue's two functions, for a run in which no service can be
// started: they answer alike where there is one.
int main(int argc, char **)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1)
    {
        printf("session create %d", RexxCreateSessionQueue());
        printf(" delete %d\n", RexxDeleteSessionQueue());
        return 0;
    }
    char *block = (char *)RexxAllocateMemory(5000);
    memset(block, 'x', 5000);
    printf("memory %d", block != NULL);
    printf(" free %d", RexxFreeMemory(block));
    printf(" null %d\n", RexxFreeMemory(NULL));
    functions();
    subcoms();
    exits();
    macros();
    queues();
    session();
    printf("shut down %d\n", RexxShutDownAPI());
    return 0;
}
