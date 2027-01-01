// A native call from instance A must not inspect B's entered activation
// while holding only A's baton. B is active on a different host thread.
#include <oorexxapi.h>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <thread>

static RexxThreadContext *foreign_root;
static std::atomic<bool> foreign_entered(false), release_foreign(false), foreign_ok(false);

RexxRoutine0(RexxObjectPtr, Hold)
{
    foreign_entered = true;
    while (!release_foreign)
        std::this_thread::yield();
    return context->NewStringFromAsciiz("B");
}

RexxRoutine0(RexxObjectPtr, TryForeign)
{
    return foreign_root->NewStringFromAsciiz("not B's thread");
}

static RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(Hold, Hold),
    REXX_TYPED_ROUTINE(TryForeign, TryForeign),
    REXX_LAST_ROUTINE()
};
static RexxPackageEntry pkg = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "RootCross", "1.0", NULL, NULL, routines, NULL
};

int main()
{
    std::atomic<bool> setup_failed(false);
    std::thread other([&] {
        RexxInstance *instance = nullptr;
        if (!RexxCreateInterpreter(&instance, &foreign_root, nullptr))
        {
            setup_failed = true;
            return;
        }
        const char *source = "return Hold()";
        if (!foreign_root->RegisterLibrary("RootCross", &pkg))
        {
            setup_failed = true;
            instance->Terminate();
            return;
        }
        auto routine = foreign_root->NewRoutine("hold", source, strlen(source));
        if (!routine)
        {
            setup_failed = true;
            instance->Terminate();
            return;
        }
        auto answer = foreign_root->CallRoutine(routine, NULLOBJECT);
        foreign_ok = answer && !foreign_root->CheckCondition() &&
            strcmp(foreign_root->ObjectToStringValue(answer), "B") == 0;
        instance->Terminate();
    });
    while (!foreign_entered && !setup_failed)
        std::this_thread::yield();
    if (setup_failed)
    {
        other.join();
        return 1;
    }

    RexxInstance *instance = nullptr;
    RexxThreadContext *root = nullptr;
    bool rejected = false;
    if (RexxCreateInterpreter(&instance, &root, nullptr))
    {
        if (root->RegisterLibrary("RootCross", &pkg))
        {
            const char *source = "return TryForeign()";
            auto routine = root->NewRoutine("try-foreign", source, strlen(source));
            auto answer = routine ? root->CallRoutine(routine, NULLOBJECT) : NULLOBJECT;
            RexxCondition condition = {};
            if (root->CheckCondition())
                root->DecodeConditionInfo(root->GetConditionInfo(), &condition);
            rejected = routine && !answer && condition.code == 98983;
            root->ClearCondition();
        }
        instance->Terminate();
    }
    release_foreign = true;
    other.join();
    if (!rejected || !foreign_ok)
        return 2;
    puts("foreign callback rejected on A; B remained intact");
}
