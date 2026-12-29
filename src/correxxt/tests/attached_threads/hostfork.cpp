// A host that runs a program with `RexxStart` and forks right after it, 200 times. Each child runs two
// programs. It prints in how many children both answered, where one that hangs is ended.
#include <cstdio>
#include <cstring>
#include <sys/wait.h>
#include <unistd.h>
#include "oorexxapi.h"
#include "rexx.h"

static bool runs()
{
    const char *source = "return 1 + 1";
    RXSTRING program[2];
    program[0].strptr = const_cast<char *>(source);
    program[0].strlength = strlen(source);
    program[1].strptr = NULL;
    program[1].strlength = 0;
    char buffer[16];
    RXSTRING result = {sizeof buffer, buffer};
    short code = 0;
    return RexxStart(0, NULL, "two", program, NULL, RXCOMMAND, NULL, &code, &result) == 0 &&
           code == 2;
}

int main()
{
    int answered = 0;
    for (int child = 0; child < 200; child++)
    {
        runs();
        // The thread that ran the program is still ending it, more or less far.
        usleep(child % 8 * 10);
        pid_t process = fork();
        if (process == 0)
        {
            alarm(10);
            _exit(runs() && runs() ? 0 : 1);
        }
        int status = 1;
        waitpid(process, &status, 0);
        answered += status == 0;
    }
    printf("%d of 200\n", answered);
    return 0;
}
