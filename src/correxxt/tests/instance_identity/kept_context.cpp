// A call context kept by one activity's native call and used by another activity's. Built as the
// extension `keptcontext`. `KcKeep(object, message)` keeps its call context, sends `message` to
// `object` and then waits, outside any callback, until `KcRelease` runs. `KcSettings` answers the
// digits, the fuzz and the form that the kept context gives, and the class of its routine.
// `KcAsk(n)` makes one other query of it.
#include <pthread.h>
#include <stdio.h>
#include "oorexxapi.h"

static RexxCallContext *kept = NULL;
static bool released = false;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;

RexxRoutine2(int, KcKeep, RexxObjectPtr, object, CSTRING, message)
{
    kept = context;
    context->SendMessage0(object, message);
    pthread_mutex_lock(&lock);
    while (!released)
    {
        pthread_cond_wait(&changed, &lock);
    }
    pthread_mutex_unlock(&lock);
    return 0;
}

RexxRoutine0(int, KcRelease)
{
    pthread_mutex_lock(&lock);
    released = true;
    pthread_cond_signal(&changed);
    pthread_mutex_unlock(&lock);
    return 0;
}

RexxRoutine0(RexxObjectPtr, KcSettings)
{
    size_t digits = kept->GetContextDigits();
    size_t fuzz = kept->GetContextFuzz();
    int form = (int)kept->GetContextForm();
    int routine = kept->GetRoutine() != NULLOBJECT;
    char text[80];
    snprintf(text, sizeof text, "%zu %zu %d %d", digits, fuzz, form, routine);
    return context->String(text);
}

RexxRoutine1(int, KcAsk, int, query)
{
    switch (query)
    {
        case 1: return kept->GetContextVariable("X") != NULLOBJECT;
        case 2: kept->SetContextVariable("X", context->String("set")); return 0;
        case 3: kept->DropContextVariable("X"); return 0;
        case 4: return kept->GetAllContextVariables() != NULLOBJECT;
        case 5: return kept->ResolveStemVariable(context->String("S.")) != NULLOBJECT;
        case 6: return kept->GetArguments() != NULLOBJECT;
        case 7: return kept->GetCallerContext() != NULLOBJECT;
        default: return kept->FindContextClass("KEEPER") != NULLOBJECT;
    }
}

RexxRoutineEntry keptcontext_routines[] = {
    REXX_TYPED_ROUTINE(KcKeep, KcKeep),
    REXX_TYPED_ROUTINE(KcRelease, KcRelease),
    REXX_TYPED_ROUTINE(KcSettings, KcSettings),
    REXX_TYPED_ROUTINE(KcAsk, KcAsk),
    REXX_LAST_ROUTINE()
};
RexxPackageEntry keptcontext_package_entry = {
    STANDARD_PACKAGE_HEADER
    REXX_INTERPRETER_4_0_0,
    "keptcontext", "1.0.0", NULL, NULL, keptcontext_routines, NULL
};
OOREXX_GET_PACKAGE(keptcontext);
