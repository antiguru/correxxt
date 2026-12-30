// A host calls routines whose work the interpreter hands to a thread of its own: a copy of a long
// file, a move of one to another file system, and a wait for a child of the host.
//
// Usage: hostroutine. It prints what each routine answered, and the condition it left.
#include <cstdio>
#include <string>
#include <sys/stat.h>
#include <unistd.h>
#include "oorexxapi.h"

static const off_t LENGTH = 2 << 20;

static void call(RexxThreadContext *context, const std::string &source)
{
    RexxRoutineObject routine = context->NewRoutine("called", source.c_str(), source.size());
    RexxObjectPtr answer = context->CallRoutine(routine, NULLOBJECT);
    printf("%s %d\n", answer == NULLOBJECT ? "null" : context->ObjectToStringValue(answer),
           (int)context->CheckCondition());
    context->ClearCondition();
}

int main()
{
    setvbuf(stdout, NULL, _IONBF, 0);
    std::string moved = "/dev/shm/hostroutine-" + std::to_string(getpid());
    struct stat here, there;
    FILE *file = fopen("long", "w");
    if (file == NULL || ftruncate(fileno(file), LENGTH) != 0 || fclose(file) != 0
        || stat("long", &here) != 0 || stat("/dev/shm", &there) != 0)
    {
        return 1;
    }
    if (here.st_dev == there.st_dev)
    {
        printf("/dev/shm is no file system of its own, so a move there copies nothing\n");
        return 1;
    }
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
    {
        return 1;
    }
    call(context, "return 'copy' SysFileCopy('long', 'copy')");
    printf("copied %d\n", stat("copy", &here) == 0 && here.st_size == LENGTH);
    call(context, "return 'move' SysFileMove('long', '" + moved + "')");
    printf("moved %d\n", stat(moved.c_str(), &here) == 0 && here.st_size == LENGTH);
    unlink(moved.c_str());
    if (fork() == 0)
    {
        usleep(500000);
        _exit(3);
    }
    call(context, "return 'wait' SysWait() / 256");
    instance->Terminate();
    printf("ends\n");
    return 0;
}
