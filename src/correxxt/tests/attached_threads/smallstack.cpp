// A host that calls RexxStart on threads with a small stack.
//
// Usage: smallstack. Runs a program of nested DOs, one of nested IFs, a plain one, and ones that
// recurse until the stack is used up, and prints what RexxStart answers.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <pthread.h>
#include <string>
#include "oorexxapi.h"

static std::string repeated(const char *text, int count)
{
    std::string all;
    for (int at = 0; at < count; at++)
    {
        all += text;
    }
    return all;
}

static void *start(void *text)
{
    std::string &program = *(std::string *)text;
    RXSTRING source[2] = {}, result = {};
    MAKERXSTRING(source[0], (char *)program.data(), program.size());
    short code = 0;
    int status = RexxStart(0, NULL, "program", source, "CMD", RXCOMMAND, NULL, &code, &result);
    if (source[1].strptr != NULL)
    {
        RexxFreeMemory(source[1].strptr);
    }
    printf("status %d\n", status);
    fflush(stdout);
    return NULL;
}

static void start_on(size_t kibibytes, std::string program)
{
    pthread_attr_t attributes;
    pthread_attr_init(&attributes);
    pthread_attr_setstacksize(&attributes, kibibytes * 1024);
    pthread_t thread;
    if (pthread_create(&thread, &attributes, start, &program) != 0)
    {
        exit(9);
    }
    pthread_join(thread, NULL);
}

int main()
{
    const int deep = 3000;
    start_on(512, repeated("do;", deep) + "say '512 KiB:' " + std::to_string(deep) + ";" + repeated("end;", deep));
    start_on(512, repeated("if 1 then ", deep) + "say '512 KiB:' " + std::to_string(deep));
    start_on(128, "say '128 KiB:' .array~of(3, 1, 2)~sort~last");
    // A sort, a conversion to a string and an operator, each of which calls the method that asked.
    for (const char *asked : {".array~of(2, 1)~sortWith(self)", "x = '' || self", "x = self + 1"})
    {
        for (size_t kibibytes : {512, 8192})
        {
            start_on(kibibytes, std::string("signal on syntax; .t~new~deeper\n"
                                            "syntax: say condition('o')~code; exit\n"
                                            "::class t\n::method deeper\n") + asked + "; return 1\n"
                                "::method compare\nself~deeper; return 0\n"
                                "::method makeString\nself~deeper; return ''\n"
                                "::method '+'\nself~deeper; return 0");
        }
    }
    return 0;
}
