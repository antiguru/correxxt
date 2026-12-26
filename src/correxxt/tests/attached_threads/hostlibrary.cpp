// A host that registers a native library of its own, and a program that calls its routines and
// methods.
//
// Usage: hostlibrary. Prints what the calls answer.
#include <cstdio>
#include <cstring>
#include "oorexxapi.h"

RexxRoutine2(logical_t, IsType, RexxObjectPtr, object, CSTRING, name)
{
    return context->IsOfType(object, name);
}

RexxRoutine0(logical_t, KeepsPointer)
{
    int target = 0;
    RexxPointerObject pointer = context->NewPointer(&target);
    return context->PointerValue(pointer) == &target;
}

RexxRoutine0(int, Refuse)
{
    context->InvalidRoutine();
    return 5;
}

// Displays the error `code`, or none for 0, and answers what DisplayCondition did.
RexxRoutine1(int, Display, int, code)
{
    if (code != 0)
    {
        context->RaiseException1(code, context->String("shown"));
    }
    int answer = (int)context->DisplayCondition();
    context->ClearCondition();
    return answer;
}

RexxRoutine3(RexxObjectPtr, SendScoped, RexxObjectPtr, object, CSTRING, name, RexxObjectPtr, scope)
{
    return context->SendMessageScoped(object, name, (RexxClassObject)scope, context->NewArray(0));
}

RexxMethod1(RexxObjectPtr, SetText, CSTRING, text)
{
    RexxBufferObject buffer = context->NewBuffer(strlen(text) + 1);
    strcpy((char *)context->BufferData(buffer), text);
    context->SetObjectVariable("CSELF", buffer);
    return NULLOBJECT;
}

RexxRoutine2(CSTRING, TextOf, RexxObjectPtr, object, RexxObjectPtr, scope)
{
    POINTER text = context->ObjectToCSelf(object, scope);
    return text == NULL ? "none" : (CSTRING)text;
}

static RexxRoutineEntry routines[] = {REXX_TYPED_ROUTINE(IsType, IsType), REXX_TYPED_ROUTINE(KeepsPointer, KeepsPointer),
    REXX_TYPED_ROUTINE(Refuse, Refuse), REXX_TYPED_ROUTINE(Display, Display),
    REXX_TYPED_ROUTINE(SendScoped, SendScoped), REXX_TYPED_ROUTINE(TextOf, TextOf), REXX_LAST_ROUTINE()};
static RexxMethodEntry methods[] = {REXX_METHOD(SetText, SetText), REXX_LAST_METHOD()};
static RexxPackageEntry package = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "HostLibrary", "1.0", NULL, NULL, routines, methods};

static const char program[] =
    "say 'types' isType('a', 'string') isType('a', 'STRING') isType(.array~new, 'object')-\n"
    "  isType('a', 'array') isType('a', 'nonesuch')\n"
    "say 'pointer' keepsPointer()\n"
    "call report 'refuse()'\n"
    "say 'displayed' display(0) display(93900) display(40001)\n"
    "a = .first~new\n"
    "b = .second~new\n"
    "say 'scoped' sendScoped(b, 'who', .second) sendScoped(b, 'who', .first)\n"
    "call report 'sendScoped(a, \"who\", .second)'\n"
    "call report 'sendScoped(b, \"who\", .string)'\n"
    "call report 'sendScoped(b, \"who\", .object)'\n"
    "call report 'sendScoped(b, \"who\", 5)'\n"
    "call report 'sendScoped(.third~new, \"who\", .string)'\n"
    "b~setFirst('one')\n"
    "say 'text' textOf(b, .second) textOf(b, .first) textOf(b, .object)\n"
    "b~setSecond('two')\n"
    "say 'text' textOf(b, .second) textOf(b, .first) textOf(b, .object)\n"
    "exit\n"
    "report:\n"
    "  signal on syntax\n"
    "  signal on nomethod\n"
    "  interpret 'say' arg(1)\n"
    "  return\n"
    "syntax: say condition('o')~code 'for' arg(1); return\n"
    "nomethod: say 'no method' condition('d') 'for' arg(1); return\n"
    "::class first\n"
    "::method who; return 'first'\n"
    "::method setFirst external 'LIBRARY HostLibrary SetText'\n"
    "::class second subclass first\n"
    "::method who; return 'second'\n"
    "::method setSecond external 'LIBRARY HostLibrary SetText'\n"
    "::class third subclass first\n"
    "::method unknown; return 'unknown' arg(1)\n"
    "::routine isType external 'LIBRARY HostLibrary IsType'\n"
    "::routine keepsPointer external 'LIBRARY HostLibrary KeepsPointer'\n"
    "::routine refuse external 'LIBRARY HostLibrary Refuse'\n"
    "::routine display external 'LIBRARY HostLibrary Display'\n"
    "::routine sendScoped external 'LIBRARY HostLibrary SendScoped'\n"
    "::routine textOf external 'LIBRARY HostLibrary TextOf'\n";

int main()
{
    setvbuf(stdout, NULL, _IONBF, 0);
    RexxInstance *instance;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL))
    {
        return 9;
    }
    printf("registered %d\n", (int)context->RegisterLibrary("HostLibrary", &package));
    printf("again %d\n", (int)context->RegisterLibrary("HostLibrary", &package));
    RexxRoutineObject routine = context->NewRoutine("program", program, strlen(program));
    if (routine != NULLOBJECT)
    {
        context->CallRoutine(routine, context->NewArray(0));
    }
    if (context->CheckCondition())
    {
        context->DisplayCondition();
    }
    instance->Terminate();
    return 0;
}
