// A host whose second thread gives up rights of its own, as Linux lets one thread do.
//
// The first thread runs a program three times with `RexxStart`, so that the last starts from what
// the process keeps, then the second does, and the first once more. The program prints whether the
// commands it runs may gain rights and whose they are. Run by another user than root, the second
// thread keeps its user.
#include <cstdio>
#include <cstring>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <thread>
#include <unistd.h>
#include "rexx.h"

static void run()
{
    char source[] = "address system 'grep NoNewPrivs /proc/self/status; id -u'";
    RXSTRING instore[2];
    MAKERXSTRING(instore[0], source, strlen(source));
    MAKERXSTRING(instore[1], NULL, 0);
    RXSTRING result;
    MAKERXSTRING(result, NULL, 0);
    short code = 0;
    RexxStart(0, NULL, "rights", instore, "SYSTEM", RXCOMMAND, NULL, &code, &result);
}

int main()
{
    for (int time = 0; time < 3; time++)
    {
        run();
    }
    std::thread([] {
        prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        if (geteuid() == 0)
        {
            // Not `setresuid`, which the C library makes every thread do.
            syscall(SYS_setresuid, 65534, 65534, 0);
        }
        run();
    }).join();
    run();
    return 0;
}
