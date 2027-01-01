// Host fork while its original embedding is live, both idle and from
// one of its own native callbacks. The child only uses its own instance.
#include <oorexxapi.h>
#define INCL_REXXSAA
#include <rexx.h>
#include <cstdio>
#include <cstring>
#include <sys/wait.h>
#include <unistd.h>

static RexxInstance *parent;
static RexxThreadContext *root;

static bool answers(RexxThreadContext *context)
{
    const char *text = "return 6 * 7";
    auto r = context->NewRoutine("twice", text, strlen(text));
    auto answer = r ? context->CallRoutine(r, NULLOBJECT) : NULLOBJECT;
    return answer && strcmp(context->ObjectToStringValue(answer), "42") == 0 &&
        !context->CheckCondition();
}

static int fork_child(bool stale)
{
    pid_t child = fork();
    if (child == 0)
    {
        alarm(10);
        if (stale)
        {
            parent->Halt();
            parent->SetTrace(1);
            if (RexxVariablePool(nullptr) != RXSHV_NOAVL)
                _exit(7);
            short code = 0;
            RXSTRING result = {0, nullptr};
            if (RexxCallBack("missing", 0, nullptr, &code, &result) != RX_CB_NOTSTARTED)
                _exit(8);
            if (root->NewStringFromAsciiz("inherited") != NULLOBJECT)
                _exit(2);
            RexxThreadContext *old = root;
            if (parent->AttachThread(&old) || old != nullptr)
                _exit(3);
            root->HaltThread();
            root->SetThreadTrace(1);
            root->DetachThread();
            parent->Terminate();
        }
        RexxInstance *fresh = nullptr;
        RexxThreadContext *context = nullptr;
        if (!RexxCreateInterpreter(&fresh, &context, nullptr) || !answers(context))
            _exit(4);
        fresh->Terminate();
        _exit(0);
    }
    if (child < 0)
        return 5;
    int status = 0;
    if (waitpid(child, &status, 0) != child)
        return 6;
    if (WIFSIGNALED(status))
        return 128 + WTERMSIG(status);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 6;
}

RexxRoutine0(int, ForkChild)
{
    // The child inherits this thread's native entry but exits without
    // returning into the parent's copied Rexx program.
    return fork_child(true);
}
static RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(ForkChild, ForkChild), REXX_LAST_ROUTINE()
};
static RexxPackageEntry pkg = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "RootFork", "1.0", NULL, NULL, routines, NULL
};

int main(int argc, char **argv)
{
    if (!RexxCreateInterpreter(&parent, &root, nullptr) || !answers(root))
        return 1;
    fflush(stdout);
    bool active = argc > 1 && strcmp(argv[1], "active") == 0;
    bool stale = argc > 1 && strcmp(argv[1], "stale") == 0;
    int status;
    if (active)
    {
        if (!root->RegisterLibrary("RootFork", &pkg))
            return 2;
        const char *source = "return ForkChild()";
        auto routine = root->NewRoutine("fork-child", source, strlen(source));
        auto answer = routine ? root->CallRoutine(routine, NULLOBJECT) : NULLOBJECT;
        if (!answer || root->CheckCondition())
            return 3;
        wholenumber_t result;
        if (!root->ObjectToWholeNumber(answer, &result))
            return 4;
        status = (int)result;
    }
    else
        status = fork_child(stale);
    bool parent_ok = answers(root);
    parent->Terminate();
    if (status || !parent_ok)
    {
        std::fprintf(stderr, "child status %d, parent %d\n", status, (int)parent_ok);
        return 5;
    }
    puts("fresh child and original parent both answered");
}
