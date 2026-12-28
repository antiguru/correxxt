// The conditions that an embedding host's own calls leave, on the thread that created the
// instance and on one that attaches: no Rexx code runs below them, so the host is no level of
// theirs.
//
// Usage: hostcondition. Prints, for each call, the condition's code, the entries that say where it
// arose, and how many frames it lists.
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <thread>
#include "oorexxapi.h"

static const char *entry(RexxThreadContext *context, RexxDirectoryObject object, const char *name)
{
    RexxObjectPtr item = context->DirectoryAt(object, name);
    return item == NULLOBJECT ? "none" : context->ObjectToStringValue(item);
}

static void report(RexxThreadContext *context, const char *call, RexxDirectoryObject object)
{
    RexxObjectPtr frames = context->SendMessage0(context->DirectoryAt(object, "STACKFRAMES"),
                                                 "ITEMS");
    printf("%s: %s PROGRAM [%s] POSITION %s PACKAGE %s, frames %s\n", call,
           entry(context, object, "CODE"), entry(context, object, "PROGRAM"),
           entry(context, object, "POSITION"),
           context->DirectoryAt(object, "PACKAGE") == NULLOBJECT ? "none" : "given",
           context->ObjectToStringValue(frames));
}

static void report(RexxThreadContext *context, const char *call)
{
    report(context, call, context->GetConditionInfo());
    context->ClearCondition();
}

static void run(RexxThreadContext *context, const char *name, const char *source)
{
    RexxRoutineObject routine = context->NewRoutine(name, source, strlen(source));
    context->CallRoutine(routine, NULLOBJECT);
}

// Prints what Rexx code left in `.local` as `said`. It says nothing itself, since ooRexx's own
// output of an attached thread can come after what the host prints later.
static void heard(RexxThreadContext *context)
{
    RexxObjectPtr said = context->DirectoryAt(context->GetLocalEnvironment(), "SAID");
    printf("in Rexx %s\n", context->ObjectToStringValue(said));
}

// Runs `source` as a routine and leaves nothing of its condition.
RexxRoutine1(RexxObjectPtr, runs, CSTRING, source)
{
    context->CallRoutine(context->NewRoutine("inner", source, strlen(source)), NULLOBJECT);
    context->ClearCondition();
    return NULLOBJECT;
}

// Sends a message that nothing answers, prints the condition while it holds it, and returns with
// it.
RexxRoutine1(RexxObjectPtr, sends, OPTIONAL_RexxObjectPtr, unused)
{
    context->SendMessage0(context->String("a"), "NOSUCH");
    report(context->threadContext, "  held", context->GetConditionInfo());
    return NULLOBJECT;
}

// As `sends`, for a condition the routine raises itself and never asks for.
RexxRoutine1(RexxObjectPtr, raises, OPTIONAL_RexxObjectPtr, unused)
{
    context->RaiseException0(Rexx_Error_Invalid_argument);
    return NULLOBJECT;
}

// Calls `routine` by its CALL message, and prints the condition that returns with it.
RexxRoutine1(RexxObjectPtr, nests, RexxObjectPtr, routine)
{
    context->SendMessage0(routine, "CALL");
    report(context->threadContext, "  nested", context->GetConditionInfo());
    return NULLOBJECT;
}

static RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(runs, runs), REXX_TYPED_ROUTINE(sends, sends),
    REXX_TYPED_ROUTINE(raises, raises), REXX_TYPED_ROUTINE(nests, nests), REXX_LAST_ROUTINE()};

static RexxPackageEntry library = {STANDARD_PACKAGE_HEADER REXX_CURRENT_INTERPRETER_VERSION,
                                   "hostcondition", "1.0", NULL, NULL, routines, NULL};

static const char natives[] =
    "::routine runs public external 'LIBRARY hostcondition runs'\n"
    "::routine sends public external 'LIBRARY hostcondition sends'\n"
    "::routine raises public external 'LIBRARY hostcondition raises'\n"
    "::routine nests public external 'LIBRARY hostcondition nests'";

// Prints and clears the condition with which a native routine returned to its host. No Rexx code
// ran: ooRexx's object then has no `PROGRAM` and correxxt's an empty one, printed alike.
static void returned(RexxThreadContext *context, const char *call)
{
    RexxDirectoryObject object = context->GetConditionInfo();
    if (context->DirectoryAt(object, "PROGRAM") == NULLOBJECT)
    {
        context->DirectoryPut(object, context->NullString(), "PROGRAM");
    }
    report(context, call, object);
    context->ClearCondition();
}

// The conditions of native routines of the package `natives`, called by the host itself, by their
// CALL message and from Rexx code of another package.
static void in_natives(RexxThreadContext *context, RexxDirectoryObject natives)
{
    const char *caller = "use arg routine, argument\n\nroutine~call(argument)";
    RexxRoutineObject calls = context->NewRoutine("caller", caller, strlen(caller));
    RexxObjectPtr sends = context->DirectoryAt(natives, "SENDS");
    context->CallRoutine((RexxRoutineObject)sends, NULLOBJECT);
    returned(context, "CallRoutine of a native routine");
    context->SendMessage0(sends, "CALL");
    returned(context, "CALL of a native routine");
    for (const char *name : {"SENDS", "RAISES"})
    {
        RexxObjectPtr routine = context->DirectoryAt(natives, name);
        context->CallRoutine(calls, context->ArrayOfTwo(routine, context->String("")));
        report(context, name);
        context->CallRoutine(calls, context->ArrayOfTwo(context->DirectoryAt(natives, "NESTS"),
                                                        routine));
        context->ClearCondition();
    }
}

static void calls(RexxThreadContext *context)
{
    context->CallProgram("/no/such/program.rex", NULLOBJECT);
    report(context, "CallProgram");
    context->LoadPackage("/no/such/package.cls");
    report(context, "LoadPackage");
    context->SendMessage0(context->String("a"), "NOSUCH");
    report(context, "SendMessage");
    context->RaiseException0(Rexx_Error_Invalid_argument);
    report(context, "RaiseException");
    run(context, "fails", "\nx = 1 / 0");
    report(context, "CallRoutine");
    run(context, "passes on", "signal on syntax\nx = 1 / 0\nsyntax: raise propagate");
    report(context, "RAISE PROPAGATE");
    // A message's condition object is built once it is asked for, from the levels there were. The
    // second call has the host's own message as one more.
    const char *source = "m = .message~new('a', 'NOSUCH')\nsignal on syntax\nm~send\n"
                         "syntax: .local~said = m~errorCondition~program "
                         "m~errorCondition~stackFrames~items .context~stackFrames~items";
    run(context, "message", source);
    heard(context);
    context->SendMessage0(context->NewRoutine("message", source, strlen(source)), "CALL");
    heard(context);
    // The levels there were, where the message fails below a native routine that the host calls.
    RexxPackageObject package = context->LoadPackageFromData("natives", natives, strlen(natives));
    context->CallRoutine(
        (RexxRoutineObject)context->DirectoryAt(context->GetPackageRoutines(package), "RUNS"),
        context->ArrayOfOne(context->String(".local~said = .context~stackFrames~items\n"
                                            ".local~failed = .message~new('a', 'NOSUCH')\n"
                                            ".local~failed~send")));
    heard(context);
    RexxObjectPtr failed = context->DirectoryAt(context->GetLocalEnvironment(), "FAILED");
    report(context, "message below a native routine",
           (RexxDirectoryObject)context->SendMessage0(failed, "ERRORCONDITION"));
    in_natives(context, context->GetPackageRoutines(package));
}

int main()
{
    RexxInstance *instance = NULL;
    RexxThreadContext *context = NULL;
    if (RexxCreateInterpreter(&instance, &context, NULL) != 1)
    {
        return 1;
    }
    context->RegisterLibrary("hostcondition", &library);
    calls(context);
    std::thread([instance] {
        RexxThreadContext *attached = NULL;
        if (instance->AttachThread(&attached))
        {
            printf("attached\n");
            calls(attached);
            attached->DetachThread();
        }
    }).join();
    instance->Terminate();
    return 0;
}
