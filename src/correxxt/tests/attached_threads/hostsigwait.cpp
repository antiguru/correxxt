// A host runs an instance, then blocks SIGTERM in its own thread and waits for the signal.
//
// It sends itself the signal once no thread that the instance ran on would take it, or after 5 s,
// which is less than such a thread waits for the next instance.
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dirent.h>
#include <unistd.h>
#include "oorexxapi.h"

// Whether a thread of this process other than this one has SIGTERM unblocked.
static bool taken()
{
    bool found = false;
    DIR *tasks = opendir("/proc/self/task");
    while (struct dirent *task = readdir(tasks))
    {
        char path[300];
        snprintf(path, sizeof path, "/proc/self/task/%s/status", task->d_name);
        FILE *status = atoi(task->d_name) == getpid() ? NULL : fopen(path, "r");
        char line[256];
        while (status != NULL && fgets(line, sizeof line, status) != NULL)
        {
            if (strncmp(line, "SigBlk:", 7) == 0)
            {
                found |= (strtoull(line + 7, NULL, 16) >> (SIGTERM - 1) & 1) == 0;
            }
        }
        if (status != NULL)
        {
            fclose(status);
        }
    }
    closedir(tasks);
    return found;
}

int main()
{
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
    {
        return 1;
    }
    instance->Terminate();
    sigset_t term;
    sigemptyset(&term);
    sigaddset(&term, SIGTERM);
    pthread_sigmask(SIG_BLOCK, &term, NULL);
    for (int tries = 0; tries < 500 && taken(); tries++)
    {
        usleep(10000);
    }
    kill(getpid(), SIGTERM);
    int signal = 0;
    sigwait(&term, &signal);
    printf("%s\n", signal == SIGTERM ? "SIGTERM" : "another");
    return 0;
}
