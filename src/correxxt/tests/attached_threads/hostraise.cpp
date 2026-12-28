// Conditions that native code raises by name, where no Rexx code is their caller: those a host
// raises itself, those a native routine returns to its host with, and those one returns with to
// native code that Rexx code with traps called.
//
// Usage: hostraise. Prints, for each, what the native code holds.
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include "oorexxapi.h"

static const char *const names[] = {"HALT", "NOMETHOD", "USER MINE", "NOVALUE", "SYNTAX"};

static const char *entry(RexxThreadContext *context, RexxDirectoryObject object, const char *name)
{
    RexxObjectPtr item = context->DirectoryAt(object, name);
    return item == NULLOBJECT ? "none" : context->ObjectToStringValue(item);
}

static void held(RexxThreadContext *context, RexxObjectPtr answer, bool program)
{
    if (answer != NULLOBJECT)
    {
        printf(" answers %s", context->ObjectToStringValue(answer));
    }
    if (!context->CheckCondition())
    {
        printf(" holds nothing\n");
        return;
    }
    RexxDirectoryObject object = context->GetConditionInfo();
    printf(" holds %s %s [%s]", entry(context, object, "CONDITION"),
           entry(context, object, "CODE"), entry(context, object, "DESCRIPTION"));
    if (program)
    {
        printf(" PROGRAM [%s]", entry(context, object, "PROGRAM"));
    }
    printf("\n");
    context->ClearCondition();
    if (context->CheckCondition())
    {
        printf("still held\n");
    }
}

RexxRoutine1(RexxObjectPtr, raises, CSTRING, name)
{
    if (strcmp(name, "SYNTAX") == 0)
    {
        context->RaiseException0(Rexx_Error_Invalid_argument);
    }
    else
    {
        context->RaiseCondition(name, context->String("text"), NULLOBJECT, context->String("its"));
    }
    return context->String("own");
}

RexxRoutine2(RexxObjectPtr, calls, RexxObjectPtr, routine, RexxObjectPtr, name)
{
    held(context->threadContext,
         context->CallRoutine((RexxRoutineObject)routine, context->ArrayOfOne(name)), false);
    return NULLOBJECT;
}

static RexxRoutineEntry routines[] = {REXX_TYPED_ROUTINE(raises, raises),
                                      REXX_TYPED_ROUTINE(calls, calls), REXX_LAST_ROUTINE()};

static RexxPackageEntry library = {STANDARD_PACKAGE_HEADER REXX_CURRENT_INTERPRETER_VERSION,
                                   "hostraise", "1.0", NULL, NULL, routines, NULL};

#define NATIVES                                                                                    \
    "\n::routine raises public external 'LIBRARY hostraise raises'"                                \
    "\n::routine calls public external 'LIBRARY hostraise calls'"

int main()
{
    setvbuf(stdout, NULL, _IONBF, 0);
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    if (RexxCreateInterpreter(&instance, &context, NULL) != 1)
    {
        return 1;
    }
    context->RegisterLibrary("hostraise", &library);
    RexxPackageObject natives =
        context->LoadPackageFromData("natives", NATIVES, strlen(NATIVES));
    RexxRoutineObject raises = (RexxRoutineObject)context->DirectoryAt(
        context->GetPackageRoutines(natives), "RAISES");
    for (const char *name : names)
    {
        printf("host %s", name);
        if (strcmp(name, "SYNTAX") == 0)
        {
            context->RaiseException0(Rexx_Error_Invalid_argument);
        }
        else
        {
            context->RaiseCondition(name, context->String("text"), NULLOBJECT, NULLOBJECT);
        }
        held(context, NULLOBJECT, true);
    }
    for (const char *name : names)
    {
        printf("routine %s", name);
        held(context, context->CallRoutine(raises, context->ArrayOfOne(context->String(name))),
             true);
    }
    for (const char *trap : {"signal", "call"})
    {
        char source[400];
        snprintf(source, sizeof(source),
                 "use arg name\n%s on halt name h; %s on user mine name h\n"
                 "call calls .routines~raises, name\nnop\nreturn 'untrapped'\n"
                 "h: return 'trapped'" NATIVES,
                 trap, trap);
        RexxRoutineObject routine = context->NewRoutine("traps", source, strlen(source));
        for (const char *name : names)
        {
            printf("%s on, routine %s", trap, name);
            RexxObjectPtr result =
                context->CallRoutine(routine, context->ArrayOfOne(context->String(name)));
            printf("  %s\n",
                   result == NULLOBJECT ? "none" : context->ObjectToStringValue(result));
            context->ClearCondition();
        }
    }
    instance->Terminate();
    return 0;
}
