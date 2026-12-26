#include "oorexxapi.h"

// The command environment PROBE: sends RUN to `.local~probe`, leaves any
// condition the send raised in place, and answers 5.
static RexxObjectPtr RexxEntry ProbeHandler(RexxExitContext *context, RexxStringObject,
                                            RexxStringObject)
{
    RexxObjectPtr probe = context->DirectoryAt(context->GetLocalEnvironment(), "PROBE");
    context->SendMessage0(probe, "RUN");
    return context->WholeNumber(5);
}

// The command environment WRITER: writes a line to the command's output and one
// to its error, and raises 40.1.
static RexxObjectPtr RexxEntry WriterHandler(RexxExitContext *context, RexxStringObject,
                                             RexxStringObject,
                                             RexxIORedirectorContext *redirector)
{
    redirector->WriteOutput("out", 3);
    redirector->WriteError("err", 3);
    context->RaiseException0(Rexx_Error_Incorrect_call_external);
    return NULLOBJECT;
}

// Adds the command environments PROBE and WRITER.
RexxRoutine0(RexxObjectPtr, AddProbe)
{
    context->threadContext->AddCommandEnvironment("WRITER", (REXXPFN)WriterHandler,
                                                  REDIRECTING_COMMAND_ENVIRONMENT);
    context->threadContext->AddCommandEnvironment("PROBE", (REXXPFN)ProbeHandler,
                                                  DIRECT_COMMAND_ENVIRONMENT);
    return context->String("added");
}

RexxRoutineEntry probe_routines[] = {
    REXX_TYPED_ROUTINE(AddProbe, AddProbe),
    REXX_LAST_ROUTINE()
};

RexxPackageEntry probe_package_entry = {
    STANDARD_PACKAGE_HEADER
    REXX_INTERPRETER_4_0_0,
    "PROBE",
    "1.0.0",
    NULL,
    NULL,
    probe_routines,
    NULL
};

OOREXX_GET_PACKAGE(probe);
