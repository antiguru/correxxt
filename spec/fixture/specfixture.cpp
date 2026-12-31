// The native libraries the examples of the native chapter call (`spec/src/native/`).
//
// One source, compiled three ways by the spec runner, against the public API headers only. It
// links nothing from an interpreter: every call into the interpreter goes through the context
// handed in, so the same file loads into either interpreter the examples are compared on.
//
//   SPEC_FIXTURE_PACKAGE  libspecfixture.so: a package entry with routines, methods and a loader.
//   SPEC_FIXTURE_CLASSIC  libspecclassic.so: classic function handlers only, no package entry.
//   SPEC_FIXTURE_NEWER    libspecnewer.so:   asks for a newer interpreter. Its loader marks .local.
//   SPEC_FIXTURE_RAISING  libspecraising.so: a package entry whose loader raises.
//   SPEC_FIXTURE_CALLING  libspeccalling.so: a package entry whose loader calls routines.
//
// The entries are described, by their Rexx-side behaviour, in `spec/src/native/index.md`. No
// entry keeps state of its own between calls: an interpreter may load the library once for
// several programs.

#include "oorexxapi.h"

#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

// ---------------------------------------------------------------------------------------------
// Classic function handlers: in every variant, so that the package can list one as a classic
// row and the classic library can be registered by name.

// Answers `NAME:ARGC:a1,a2,...`, with an omitted argument shown as `()`.
// Serves r[native.loading.classic-call].
extern "C" size_t RexxEntry FxClassicJoin(const char *name, size_t argc, CONSTRXSTRING *argv,
                                          const char *, RXSTRING *result)
{
    size_t room = result->strlength;
    int used = snprintf(result->strptr, room, "%s:%zu:", name, argc);
    for (size_t i = 0; i < argc && used >= 0 && (size_t)used < room; i++)
    {
        const char *sep = i == 0 ? "" : ",";
        if (argv[i].strptr == NULL)
        {
            used += snprintf(result->strptr + used, room - used, "%s()", sep);
        }
        else
        {
            used += snprintf(result->strptr + used, room - used, "%s%.*s", sep,
                             (int)argv[i].strlength, argv[i].strptr);
        }
    }
    result->strlength = (used < 0 || (size_t)used >= room) ? room - 1 : (size_t)used;
    return 0;
}

// The same handler under a name written in capitals only.
// Serves r[native.loading.classic].
extern "C" size_t RexxEntry FXCLASSICUPPER(const char *name, size_t argc, CONSTRXSTRING *argv,
                                           const char *queue, RXSTRING *result)
{
    return FxClassicJoin(name, argc, argv, queue, result);
}

// Refuses the call: a handler's non-zero answer.
// Serves r[native.loading.classic-call].
extern "C" size_t RexxEntry FxClassicFail(const char *, size_t, CONSTRXSTRING *, const char *,
                                          RXSTRING *)
{
    return 1;
}

// Answers no result: a handler that leaves no string.
// Serves r[native.loading.classic-call].
extern "C" size_t RexxEntry FxClassicNone(const char *, size_t, CONSTRXSTRING *, const char *,
                                          RXSTRING *result)
{
    result->strptr = NULL;
    result->strlength = 0;
    return 0;
}

// Sends SIGINT to its own process and returns `milliseconds` later, whatever signals come.
static void interruptThisProcess(long milliseconds)
{
    kill(getpid(), SIGINT);
    struct timespec left = {milliseconds / 1000, milliseconds % 1000 * 1000000};
    while (milliseconds > 0 && nanosleep(&left, &left) != 0)
    {
    }
}

// Sends SIGINT to its own process and answers `0` as many milliseconds later as its argument says.
// Serves r[conc.halt.signal.call].
extern "C" size_t RexxEntry FxClassicInterrupt(const char *, size_t argc, CONSTRXSTRING *argv,
                                               const char *, RXSTRING *result)
{
    if (argc != 1)
    {
        return 1;
    }
    interruptThisProcess(atol(argv[0].strptr));
    result->strptr[0] = '0';
    result->strlength = 1;
    return 0;
}

#if defined(SPEC_FIXTURE_PACKAGE)

// ---------------------------------------------------------------------------------------------
// Typed routines.

// Serves r[native.loading.package].
RexxRoutine0(CSTRING, FxHello)
{
    return "hello from specfixture";
}

// Serves r[native.calls.result].
RexxRoutine1(RexxObjectPtr, FxEcho, RexxObjectPtr, value)
{
    return value;
}

// Serves r[native.calls.conversion].
RexxRoutine1(CSTRING, FxString, CSTRING, value)
{
    return value;
}

// Serves r[native.calls.conversion].
RexxRoutine2(int32_t, FxAdd, int32_t, a, int32_t, b)
{
    return a + b;
}

// Serves r[native.calls.conversion].
RexxRoutine1(wholenumber_t, FxPositive, positive_wholenumber_t, n)
{
    return n;
}

// Serves r[native.calls.conversion].
RexxRoutine1(wholenumber_t, FxNonNegative, nonnegative_wholenumber_t, n)
{
    return n;
}

// Serves r[native.calls.conversion].
RexxRoutine1(double, FxDouble, double, d)
{
    return d;
}

// Serves r[native.calls.conversion].
RexxRoutine1(logical_t, FxLogical, logical_t, b)
{
    return b;
}

// Serves r[native.calls.isstring].
RexxRoutine1(logical_t, FxIsString, RexxObjectPtr, value)
{
    return context->IsString(value);
}

// Serves r[native.calls.conversion].
RexxRoutine1(size_t, FxItems, RexxArrayObject, a)
{
    return context->ArrayItems(a);
}

// Answers the argument, or `omitted` where the caller left it out.
// Serves r[native.calls.count].
RexxRoutine1(RexxObjectPtr, FxOptional, OPTIONAL_int32_t, n)
{
    if (argumentOmitted(1))
    {
        return context->String("omitted");
    }
    return context->Int32ToObject(n);
}

// Answers `SIZE ITEMS` of the argument array.
// Serves r[native.calls.arglist].
RexxRoutine1(RexxObjectPtr, FxArgs, ARGLIST, args)
{
    char text[64];
    snprintf(text, sizeof text, "%zu %zu", context->ArraySize(args), context->ArrayItems(args));
    return context->String(text);
}

// Answers the name the routine was called by.
// Serves r[native.calls.name].
RexxRoutine1(CSTRING, FxName, NAME, name)
{
    return name;
}

// Answers no result.
// Serves r[native.calls.result].
RexxRoutine0(RexxObjectPtr, FxNothing)
{
    return NULLOBJECT;
}

// Raises SYNTAX 40.900 with `message`, then sets the caller's variable `AFTER` and answers
// `returned`.
// Serves r[native.calls.raise].
RexxRoutine1(CSTRING, FxRaise, CSTRING, message)
{
    context->RaiseException1(Rexx_Error_Incorrect_call_user_defined, context->String(message));
    context->SetContextVariable("AFTER", context->String("ran on"));
    return "returned";
}

// Raises SYNTAX error `number`, `major * 1000 + sub`, with no substitutions, then answers
// `returned`.
// Serves r[native.calls.raise].
RexxRoutine1(CSTRING, FxRaiseNumber, wholenumber_t, number)
{
    context->RaiseException0((size_t)number);
    return "returned";
}

// Raises SYNTAX 88.907 with the substitutions `first` and `second`, each left out where it is
// omitted, then answers `returned`.
// Serves r[native.calls.raise.omitted].
RexxRoutine2(CSTRING, FxRaiseTwo, OPTIONAL_RexxObjectPtr, first, OPTIONAL_RexxObjectPtr, second)
{
    context->RaiseException2(Rexx_Error_Invalid_argument_range, first, second);
    return "returned";
}

// Raises the condition `name` with the description `description` and the extra object `extra`,
// then answers `returned`.
// Serves r[native.calls.condition].
RexxRoutine3(CSTRING, FxCondition, CSTRING, name, CSTRING, description, RexxObjectPtr, extra)
{
    context->RaiseCondition(name, context->String(description), extra, NULLOBJECT);
    return "returned";
}

// Raises the condition the condition object `condition` describes, then answers `returned`.
// Serves r[native.calls.condition-object].
RexxRoutine1(CSTRING, FxConditionObject, RexxObjectPtr, condition)
{
    context->RaiseConditionObject((RexxDirectoryObject)condition);
    return "returned";
}

// Sends `message` to `target` and answers its result, or `no result`; a condition the message
// raised is cleared and answered as `condition` followed by its code.
// Serves r[native.calls.send].
RexxRoutine2(RexxObjectPtr, FxSend, RexxObjectPtr, target, CSTRING, message)
{
    RexxObjectPtr answer = context->SendMessage0(target, message);
    if (context->CheckCondition())
    {
        RexxDirectoryObject info = context->GetConditionInfo();
        RexxObjectPtr code = context->DirectoryAt(info, "CODE");
        context->ClearCondition();
        char text[64];
        snprintf(text, sizeof text, "condition %s",
                 code == NULLOBJECT ? "?" : context->ObjectToStringValue(code));
        return context->String(text);
    }
    return answer == NULLOBJECT ? context->String("no result") : answer;
}

// Sends `message` to `target` with the method search starting at the class `scope`, and answers
// its result, or `no result`. A condition the message raised is left for the caller.
// Serves r[native.calls.send.scope].
RexxRoutine3(RexxObjectPtr, FxSendScoped, RexxObjectPtr, target, CSTRING, message,
             RexxObjectPtr, scope)
{
    RexxObjectPtr answer = context->SendMessageScoped(
        target, message, (RexxClassObject)scope, context->NewArray(0));
    if (context->CheckCondition())
    {
        return NULLOBJECT;
    }
    return answer == NULLOBJECT ? context->String("no result") : answer;
}

// Sends `message` to `target` and answers the entry `name` of the condition the message raised,
// or `(none)` where the condition has no such entry, clearing the condition; answers
// `no condition` where the message raised none.
// Serves r[native.calls.send.entries].
RexxRoutine3(RexxObjectPtr, FxSendEntry, RexxObjectPtr, target, CSTRING, message, CSTRING, name)
{
    context->SendMessage0(target, message);
    if (!context->CheckCondition())
    {
        return context->String("no condition");
    }
    RexxDirectoryObject info = context->GetConditionInfo();
    RexxObjectPtr entry = context->DirectoryAt(info, name);
    context->ClearCondition();
    return entry == NULLOBJECT ? context->String("(none)") : entry;
}

// Sends `message` to `target` and clears a condition the message raised without reading it,
// answering `cleared`, or the message's result.
// Serves r[native.calls.send.cleared].
RexxRoutine2(RexxObjectPtr, FxDiscard, RexxObjectPtr, target, CSTRING, message)
{
    RexxObjectPtr answer = context->SendMessage0(target, message);
    if (context->CheckCondition())
    {
        context->ClearCondition();
        return context->String("cleared");
    }
    return answer == NULLOBJECT ? context->String("no result") : answer;
}

// Raises the condition described by a directory.
// Serves r[native.calls.condition-object.code-spelling].
RexxRoutine1(RexxObjectPtr, FxConditionCode, RexxObjectPtr, condition)
{
    context->RaiseConditionObject(static_cast<RexxDirectoryObject>(condition));
    return NULLOBJECT;
}

// Throws the condition `name` with `rc`, `description` and `additional`, each passed on as it
// came, an omitted one as none. The call does not return, so the caller's variable `AFTER` is
// never set.
// Serves r[native.calls.throw].
RexxRoutine4(RexxObjectPtr, FxThrow, OPTIONAL_CSTRING, name, OPTIONAL_RexxObjectPtr, rc,
             OPTIONAL_RexxObjectPtr, description, OPTIONAL_RexxObjectPtr, additional)
{
    context->Throw(name, rc, (RexxStringObject)description, additional);
    context->SetContextVariable("AFTER", context->String("ran on"));
    return context->String("returned");
}

// Throws the condition the condition object `condition` describes, then sets the caller's
// variable `AFTER` and answers `returned`.
// Serves r[native.calls.throw-object].
RexxRoutine1(CSTRING, FxThrowObject, RexxObjectPtr, condition)
{
    context->ThrowObject((RexxDirectoryObject)condition);
    context->SetContextVariable("AFTER", context->String("ran on"));
    return "returned";
}

// Throws the condition the condition object `condition` describes, then raises SYNTAX 40.900
// with `after` and answers `returned`.
// Serves r[native.calls.throw-object].
RexxRoutine1(CSTRING, FxThrowObjectRaise, RexxObjectPtr, condition)
{
    context->ThrowObject((RexxDirectoryObject)condition);
    context->RaiseException1(Rexx_Error_Incorrect_call_user_defined, context->String("after"));
    return "returned";
}

// Raises the condition the condition object `condition` describes, or throws it where `how` is
// `throw`, then sets the caller's variable `SEEN` to the entry `name`, `RC` where it is omitted,
// of the condition the routine holds, as `GetConditionInfo` answers it, and answers `returned`.
// Serves r[native.calls.condition-object] and r[native.calls.condition-object.entries].
RexxRoutine3(CSTRING, FxConditionRc, RexxObjectPtr, condition, CSTRING, how, OPTIONAL_CSTRING,
             name)
{
    if (strcmp(how, "throw") == 0)
    {
        context->ThrowObject((RexxDirectoryObject)condition);
    }
    else
    {
        context->RaiseConditionObject((RexxDirectoryObject)condition);
    }
    RexxObjectPtr seen =
        context->DirectoryAt(context->GetConditionInfo(), name == NULL ? "RC" : name);
    context->SetContextVariable("SEEN", seen == NULLOBJECT ? context->String("none") : seen);
    return "returned";
}

// Sends `message` to `target`, sets the caller's variable `SEEN` to the `THROWN` entry of the
// condition the message left pending, or to `none`, and answers `returned`. It does not clear
// the condition.
// Serves r[native.calls.send.thrown].
RexxRoutine2(CSTRING, FxSendKeep, RexxObjectPtr, target, CSTRING, message)
{
    context->SendMessage0(target, message);
    RexxObjectPtr seen = context->String("none");
    if (context->CheckCondition())
    {
        seen = context->DirectoryAt(context->GetConditionInfo(), "THROWN");
    }
    context->SetContextVariable("SEEN", seen);
    return "returned";
}

// The caller's variable pool.
// Serves r[native.calls.variables].
RexxRoutine2(RexxObjectPtr, FxSetVar, CSTRING, name, RexxObjectPtr, value)
{
    context->SetContextVariable(name, value);
    return NULLOBJECT;
}

// Serves r[native.calls.variables].
RexxRoutine1(RexxObjectPtr, FxGetVar, CSTRING, name)
{
    RexxObjectPtr value = context->GetContextVariable(name);
    return value == NULLOBJECT ? context->String("(unset)") : value;
}

// Serves r[native.calls.variables].
RexxRoutine1(RexxObjectPtr, FxDropVar, CSTRING, name)
{
    context->DropContextVariable(name);
    return NULLOBJECT;
}

// Answers `DIGITS FUZZ FORM` of the caller.
// Serves r[native.calls.numeric].
RexxRoutine0(RexxObjectPtr, FxNumeric)
{
    char text[64];
    snprintf(text, sizeof text, "%zu %zu %s", context->GetContextDigits(),
             context->GetContextFuzz(), context->GetContextForm() ? "ENGINEERING" : "SCIENTIFIC");
    return context->String(text);
}

// Two rows of names that differ only in case (see the package table below).
// Serves r[native.loading.table].
RexxRoutine0(CSTRING, FxTwinFirst)
{
    return "first row";
}

// Serves r[native.loading.table].
RexxRoutine0(CSTRING, FxTwinSecond)
{
    return "second row";
}

// ---------------------------------------------------------------------------------------------
// Threads.

// A job for a thread the fixture starts: send `message` to `target` from an activity of its own,
// then stay attached, sending nothing, for `idle` seconds.
struct ThreadJob
{
    RexxInstance *instance;
    RexxObjectPtr target;
    char message[64];
    unsigned idle;
};

static void *runJob(void *arg)
{
    ThreadJob *job = (ThreadJob *)arg;
    RexxThreadContext *thread;
    if (job->instance->AttachThread(&thread))
    {
        thread->SendMessage0(job->target, job->message);
        thread->ReleaseGlobalReference(job->target);
        if (job->idle > 0)
        {
            sleep(job->idle);
        }
        thread->DetachThread();
    }
    delete job;
    return NULL;
}

static logical_t startJob(RexxCallContext *context, RexxObjectPtr target, CSTRING message,
                          unsigned idle, pthread_t *thread, const pthread_attr_t *attributes)
{
    ThreadJob *job = new ThreadJob;
    job->instance = context->threadContext->instance;
    job->target = context->RequestGlobalReference(target);
    snprintf(job->message, sizeof job->message, "%s", message);
    job->idle = idle;
    if (pthread_create(thread, attributes, runJob, job) != 0)
    {
        context->ReleaseGlobalReference(job->target);
        delete job;
        return 0;
    }
    return 1;
}

static logical_t startDetachedJob(RexxCallContext *context, RexxObjectPtr target, CSTRING message,
                                  unsigned idle)
{
    pthread_t thread;
    pthread_attr_t attributes;
    pthread_attr_init(&attributes);
    pthread_attr_setdetachstate(&attributes, PTHREAD_CREATE_DETACHED);
    logical_t started = startJob(context, target, message, idle, &thread, &attributes);
    pthread_attr_destroy(&attributes);
    return started;
}

// Starts a thread that attaches to the interpreter, sends `message` to `target`, and detaches.
// Answers at once, without waiting for the thread: 1 where it started, 0 otherwise.
// Serves r[native.threads.end].
RexxRoutine2(logical_t, FxOnThread, RexxObjectPtr, target, CSTRING, message)
{
    return startDetachedJob(context, target, message, 0);
}

// As FxOnThread, but after the message the thread stays attached, idle, for `seconds` seconds
// before it detaches.
// Serves r[native.threads.end].
RexxRoutine3(logical_t, FxOnThreadIdle, RexxObjectPtr, target, CSTRING, message,
             nonnegative_wholenumber_t, seconds)
{
    return startDetachedJob(context, target, message, (unsigned)seconds);
}

// Serves r[native.threads.attach]. The joining activity can wait while the main activity runs.
RexxRoutine2(logical_t, FxOnThreadJoin, RexxObjectPtr, target, CSTRING, message)
{
    pthread_t thread;
    if (!startJob(context, target, message, 0, &thread, NULL))
    {
        return 0;
    }
    return pthread_join(thread, NULL) == 0;
}

// Answers the interpreter instance the calling activity is given, written as an address, so
// that activities can compare theirs.
// Serves r[native.threads.instance].
RexxRoutine0(RexxObjectPtr, FxInstance)
{
    char text[32];
    snprintf(text, sizeof text, "%p", (void *)context->threadContext->instance);
    return context->String(text);
}

// Asks the interpreter to halt every activity.
// Serves r[native.threads.halt].
RexxRoutine0(RexxObjectPtr, FxHaltAll)
{
    context->threadContext->instance->Halt();
    return NULLOBJECT;
}

// Asks the interpreter to halt the calling activity.
// Serves r[native.threads.halt].
RexxRoutine0(RexxObjectPtr, FxHaltThis)
{
    context->threadContext->HaltThread();
    return NULLOBJECT;
}

// Sends SIGINT to its own process and answers 0 after `milliseconds`.
// Serves r[conc.halt.signal.call].
RexxRoutine1(int, FxInterrupt, int, milliseconds)
{
    interruptThisProcess(milliseconds);
    return 0;
}

// ---------------------------------------------------------------------------------------------
// A command handler.

// Serves r[native.handlers.answer], r[native.handlers.condition], r[native.handlers.context],
// r[native.calls.throw.handler], r[native.calls.condition-object.entries.handler],
// r[conc.halt.signal.call].
// Runs the command `WORD [VALUE]`: `rc N` answers N, `text S` answers the string S, `none`
// answers nothing, `interrupt N` sends SIGINT to its own process and answers 0 N milliseconds later,
// `error N` and `failure N` raise that condition with the return code N, `var S`
// sets the issuing program's variable `CMDVAR` to S and answers 0, `address` answers the
// environment's name, `throw NAME` throws the condition NAME with the description `from the
// handler`, and `object NAME` raises a condition from the Directory that is the entry NAME of
// `.local`. Any other command raises FAILURE with the return code -1.
static RexxObjectPtr RexxEntry fixtureCommand(RexxExitContext *context, RexxStringObject address,
                                              RexxStringObject command)
{
    char word[16] = "";
    char value[64] = "";
    sscanf(context->CString(command), "%15s %63[^\n]", word, value);
    if (strcmp(word, "rc") == 0)
    {
        return context->WholeNumber(atol(value));
    }
    if (strcmp(word, "interrupt") == 0)
    {
        interruptThisProcess(atol(value));
        return context->WholeNumber(0);
    }
    if (strcmp(word, "text") == 0)
    {
        return context->String(value);
    }
    if (strcmp(word, "none") == 0)
    {
        return NULLOBJECT;
    }
    if (strcmp(word, "error") == 0)
    {
        context->RaiseCondition("ERROR", command, NULLOBJECT, context->WholeNumber(atol(value)));
        return NULLOBJECT;
    }
    if (strcmp(word, "failure") == 0)
    {
        context->RaiseCondition("FAILURE", command, NULLOBJECT, context->WholeNumber(atol(value)));
        return NULLOBJECT;
    }
    if (strcmp(word, "var") == 0)
    {
        context->SetContextVariable("CMDVAR", context->String(value));
        return context->WholeNumber(0);
    }
    if (strcmp(word, "address") == 0)
    {
        return address;
    }
    if (strcmp(word, "throw") == 0)
    {
        context->Throw(value, NULLOBJECT, context->String("from the handler"), NULLOBJECT);
        return NULLOBJECT;
    }
    if (strcmp(word, "object") == 0)
    {
        RexxObjectPtr condition = context->DirectoryAt(context->GetLocalEnvironment(), value);
        context->RaiseConditionObject((RexxDirectoryObject)condition);
        return NULLOBJECT;
    }
    context->RaiseCondition("FAILURE", command, NULLOBJECT, context->WholeNumber(-1));
    return NULLOBJECT;
}

// Serves r[native.handlers.add].
// Adds the command handler above as the environment `name`.
RexxRoutine1(RexxObjectPtr, FxAddHandler, CSTRING, name)
{
    context->AddCommandEnvironment(name, (REXXPFN)fixtureCommand, DIRECT_COMMAND_ENVIRONMENT);
    return NULLOBJECT;
}

// Reads the input and writes to the output and the error of the command that it runs, one word of
// the command after the other, and answers 5. `in` and `rest` write what they read to the output, a
// line end as `/`.
static RexxObjectPtr RexxEntry fixtureWriter(RexxExitContext *context, RexxStringObject,
                                             RexxStringObject command,
                                             RexxIORedirectorContext *redirector)
{
    char words[256];
    snprintf(words, sizeof words, "%s", context->StringData(command));
    char *rest = NULL;
    for (char *word = strtok_r(words, " ", &rest); word != NULL; word = strtok_r(NULL, " ", &rest))
    {
        char *text = strchr(word, '=');
        text = text == NULL ? word + strlen(word) : text + 1;
        size_t length = strlen(text);
        if (strncmp(word, "out=", 4) == 0)
        {
            redirector->WriteOutput(text, length);
        }
        else if (strncmp(word, "err=", 4) == 0)
        {
            redirector->WriteError(text, length);
        }
        else if (strncmp(word, "buffer=", 7) == 0)
        {
            for (char *slash = strchr(text, '/'); slash != NULL; slash = strchr(slash, '/'))
            {
                *slash = '\n';
            }
            redirector->WriteOutputBuffer(text, length);
        }
        else if (strncmp(word, "raise=", 6) == 0)
        {
            // raise=NAME, raise=NAME/DESCRIPTION, raise=NAME//RESULT or raise=NAME/DESCRIPTION/RESULT
            RexxStringObject description = NULLOBJECT;
            RexxObjectPtr result = NULLOBJECT;
            char *slash = strchr(text, '/');
            if (slash != NULL)
            {
                *slash++ = '\0';
                char *second = strchr(slash, '/');
                if (second != NULL)
                {
                    *second++ = '\0';
                    result = context->String(second);
                }
                if (*slash != '\0')
                {
                    description = context->String(slash);
                }
            }
            context->RaiseCondition(text, description, NULLOBJECT, result);
        }
        else if (strcmp(word, "clear") == 0)
        {
            context->ClearCondition();
        }
        else if (strcmp(word, "in") == 0 || strcmp(word, "rest") == 0)
        {
            CSTRING read = NULL;
            size_t count = 0;
            if (strcmp(word, "in") == 0)
            {
                redirector->ReadInput(&read, &count);
            }
            else
            {
                redirector->ReadInputBuffer(&read, &count);
            }
            char shown[128];
            snprintf(shown, sizeof shown, "%s=%s", word, read == NULL ? "nothing" : read);
            for (char *end = strchr(shown, '\n'); end != NULL; end = strchr(end, '\n'))
            {
                char *returned = end > shown && end[-1] == '\r' ? end - 1 : end;
                memmove(returned + 1, end + 1, strlen(end));
                *returned = '/';
            }
            redirector->WriteOutput(shown, strlen(shown));
        }
        else if (strcmp(word, "see") == 0)
        {
            RexxObjectPtr target = context->DirectoryAt(context->GetLocalEnvironment(), "TARGET");
            context->SendMessage0(target, "SEE");
        }
    }
    return context->WholeNumber(5);
}

// Serves r[native.handlers.redirected] and r[native.handlers.input].
// Adds the command handler above as the environment `name`.
RexxRoutine1(RexxObjectPtr, FxAddWriter, CSTRING, name)
{
    context->AddCommandEnvironment(name, (REXXPFN)fixtureWriter, REDIRECTING_COMMAND_ENVIRONMENT);
    return NULLOBJECT;
}

// Raises the condition `name` with the description `described` and the result `res`, or SYNTAX
// 40.1 where `name` is SYNTAX, asks for its condition object, and puts `value` into that object's
// entry `entry`, or removes the entry where there is no value.
// Serves r[native.calls.condition-object.shared].
RexxRoutine3(CSTRING, FxConditionPut, CSTRING, name, CSTRING, entry, OPTIONAL_RexxObjectPtr, value)
{
    if (strcmp(name, "SYNTAX") == 0)
    {
        context->RaiseException0(Rexx_Error_Incorrect_call_external);
    }
    else
    {
        context->RaiseCondition(name, context->String("described"), NULLOBJECT,
                                context->String("res"));
    }
    RexxDirectoryObject condition = context->GetConditionInfo();
    if (value != NULLOBJECT)
    {
        context->DirectoryPut(condition, value, entry);
    }
    else
    {
        context->DirectoryRemove(condition, entry);
    }
    return "returned";
}

// Makes the request `name` of the thread interface on `object`, whatever its class is, with the
// index `A` or 1 where it takes one and `v` as the value to store: its answer, or `done` where it
// has none. A condition that it raises is left for the caller.
// Serves r[native.calls.wrong-object].
RexxRoutine2(RexxObjectPtr, FxRequest, CSTRING, name, RexxObjectPtr, object)
{
    RexxThreadContext *thread = context->threadContext;
    RexxObjectPtr value = context->String("v");
    RexxObjectPtr answer = NULLOBJECT;
#define ANSWER(request, call) else if (strcmp(name, request) == 0) answer = call
#define DO(request, call) else if (strcmp(name, request) == 0) call
#define COUNT(call) thread->WholeNumberToObject((wholenumber_t)(call))
    if (strcmp(name, "DirectoryPut") == 0) thread->DirectoryPut((RexxDirectoryObject)object, value, "A");
    ANSWER("DirectoryAt", thread->DirectoryAt((RexxDirectoryObject)object, "A"));
    ANSWER("DirectoryRemove", thread->DirectoryRemove((RexxDirectoryObject)object, "A"));
    DO("StringTablePut", thread->StringTablePut((RexxStringTableObject)object, value, "A"));
    ANSWER("StringTableAt", thread->StringTableAt((RexxStringTableObject)object, "A"));
    ANSWER("StringTableRemove", thread->StringTableRemove((RexxStringTableObject)object, "A"));
    ANSWER("SupplierItem", thread->SupplierItem((RexxSupplierObject)object));
    ANSWER("SupplierIndex", thread->SupplierIndex((RexxSupplierObject)object));
    ANSWER("SupplierAvailable", COUNT(thread->SupplierAvailable((RexxSupplierObject)object)));
    DO("SupplierNext", thread->SupplierNext((RexxSupplierObject)object));
    DO("ArrayPut", thread->ArrayPut((RexxArrayObject)object, value, 1));
    ANSWER("ArrayAt", thread->ArrayAt((RexxArrayObject)object, 1));
    ANSWER("ArrayAppend", COUNT(thread->ArrayAppend((RexxArrayObject)object, value)));
    ANSWER("ArrayAppendString", COUNT(thread->ArrayAppendString((RexxArrayObject)object, "v", 1)));
    ANSWER("ArraySize", COUNT(thread->ArraySize((RexxArrayObject)object)));
    ANSWER("ArrayItems", COUNT(thread->ArrayItems((RexxArrayObject)object)));
    ANSWER("ArrayDimension", COUNT(thread->ArrayDimension((RexxArrayObject)object)));
    DO("SetStemElement", thread->SetStemElement((RexxStemObject)object, "A", value));
    ANSWER("GetStemElement", thread->GetStemElement((RexxStemObject)object, "A"));
    DO("DropStemElement", thread->DropStemElement((RexxStemObject)object, "A"));
    DO("SetStemArrayElement", thread->SetStemArrayElement((RexxStemObject)object, 1, value));
    ANSWER("GetStemArrayElement", thread->GetStemArrayElement((RexxStemObject)object, 1));
    DO("DropStemArrayElement", thread->DropStemArrayElement((RexxStemObject)object, 1));
    ANSWER("GetAllStemElements", (RexxObjectPtr)thread->GetAllStemElements((RexxStemObject)object));
    ANSWER("GetStemValue", thread->GetStemValue((RexxStemObject)object));
    ANSWER("GetPackageRoutines", (RexxObjectPtr)thread->GetPackageRoutines((RexxPackageObject)object));
    ANSWER("GetPackagePublicRoutines",
           (RexxObjectPtr)thread->GetPackagePublicRoutines((RexxPackageObject)object));
    ANSWER("GetPackageClasses", (RexxObjectPtr)thread->GetPackageClasses((RexxPackageObject)object));
    ANSWER("GetPackagePublicClasses",
           (RexxObjectPtr)thread->GetPackagePublicClasses((RexxPackageObject)object));
    ANSWER("GetPackageMethods", (RexxObjectPtr)thread->GetPackageMethods((RexxPackageObject)object));
    ANSWER("FindPackageClass",
           (RexxObjectPtr)thread->FindPackageClass((RexxPackageObject)object, "STRING"));
    ANSWER("GetRoutinePackage", (RexxObjectPtr)thread->GetRoutinePackage((RexxRoutineObject)object));
    ANSWER("GetMethodPackage", (RexxObjectPtr)thread->GetMethodPackage((RexxMethodObject)object));
    ANSWER("VariableReferenceName",
           (RexxObjectPtr)thread->VariableReferenceName((RexxVariableReferenceObject)object));
    ANSWER("VariableReferenceValue",
           thread->VariableReferenceValue((RexxVariableReferenceObject)object));
    DO("SetVariableReferenceValue",
       thread->SetVariableReferenceValue((RexxVariableReferenceObject)object, value));
#undef ANSWER
#undef DO
#undef COUNT
    return answer == NULLOBJECT ? context->String("done") : answer;
}

// Answers an Array that NewArray makes with `size` slots.
// Serves r[native.calls.new-array].
RexxRoutine1(RexxArrayObject, FxNewArray, size_t, size)
{
    return context->NewArray(size);
}

// Calls the routine object `routine` with the items of `arguments`: its answer, `no result`, or
// `condition` and the code of a condition it raised, which is cleared.
// Serves r[native.calls.no-caller].
RexxRoutine2(RexxObjectPtr, FxCallRoutine, RexxObjectPtr, routine, RexxArrayObject, arguments)
{
    RexxObjectPtr answer = context->CallRoutine((RexxRoutineObject)routine, arguments);
    if (context->CheckCondition())
    {
        RexxCondition condition;
        context->DecodeConditionInfo(context->GetConditionInfo(), &condition);
        context->ClearCondition();
        char text[40];
        snprintf(text, sizeof text, "condition %d.%d", (int)(condition.code / 1000),
                 (int)(condition.code % 1000));
        return context->String(text);
    }
    return answer == NULLOBJECT ? context->String("no result") : answer;
}

// Calls the routine object `routine` with the items of `arguments` and answers the condition
// object of a condition it raised, which is cleared, or `no condition`.
// Serves r[native.calls.condition-object.place].
RexxRoutine2(RexxObjectPtr, FxCallCondition, RexxObjectPtr, routine, RexxArrayObject, arguments)
{
    context->CallRoutine((RexxRoutineObject)routine, arguments);
    if (!context->CheckCondition())
    {
        return context->String("no condition");
    }
    RexxDirectoryObject condition = context->GetConditionInfo();
    context->ClearCondition();
    return condition;
}

// Sends NEW to `source`, and releases the reference to the object that answers where `release` is
// true. Then sends RUN to `collector` and answers whether the object still lives.
// Serves r[native.calls.released].
RexxRoutine3(logical_t, FxStillLives, RexxObjectPtr, source, RexxObjectPtr, collector,
             logical_t, release)
{
    RexxObjectPtr weak = context->FindClass("WEAKREFERENCE");
    RexxObjectPtr made = context->SendMessage0(source, "NEW");
    RexxObjectPtr reference = context->SendMessage1(weak, "NEW", made);
    if (release)
    {
        context->ReleaseLocalReference(made);
    }
    for (int i = 0; i < 5; i++)
    {
        context->SendMessage0(source, "NEW");
    }
    context->SendMessage0(collector, "RUN");
    return context->SendMessage0(reference, "VALUE") != context->Nil();
}

// ---------------------------------------------------------------------------------------------
// Methods.

// Serves r[native.calls.method].
RexxMethod1(RexxObjectPtr, FxSelf, OSELF, self)
{
    return self;
}

// Sends SIGINT to its own process and answers 0 after `milliseconds`.
// Serves r[conc.halt.signal.call].
RexxMethod1(int, FxMethodInterrupt, int, milliseconds)
{
    interruptThisProcess(milliseconds);
    return 0;
}

// Serves r[native.calls.method].
RexxMethod1(CSTRING, FxMessage, NAME, name)
{
    return name;
}

// Serves r[dir.attribute.external]. There is no corresponding SetFxPartial entry.
RexxMethod0(CSTRING, GetFxPartial)
{
    context->DirectoryPut(context->GetLocalEnvironment(), context->True(),
                          "SPECFIXTURE.ATTRIBUTE.GET");
    return "getter ran";
}

// Serves r[native.calls.method].
RexxMethod1(RexxObjectPtr, FxScope, SCOPE, scope)
{
    return scope;
}

// Serves r[native.calls.method].
RexxMethod2(RexxObjectPtr, FxObjSet, CSTRING, name, RexxObjectPtr, value)
{
    context->SetObjectVariable(name, value);
    return NULLOBJECT;
}

// Serves r[native.calls.method].
RexxMethod1(RexxObjectPtr, FxObjGet, CSTRING, name)
{
    RexxObjectPtr value = context->GetObjectVariable(name);
    return value == NULLOBJECT ? context->String("(unset)") : value;
}

// Does what each character of `steps` says: `s` sends `message` to `target`, `v` gets the object
// variable `name`, `+` asks for the lock of the method's scope and `-` gives it up.
// Serves r[native.calls.guard].
RexxMethod4(CSTRING, FxSteps, CSTRING, steps, CSTRING, name, RexxObjectPtr, target, CSTRING,
            message)
{
    for (const char *step = steps; *step != '\0'; step++)
    {
        switch (*step)
        {
        case 's':
            context->SendMessage0(target, message);
            break;
        case 'v':
            context->GetObjectVariable(name);
            break;
        case '+':
            context->SetGuardOn();
            break;
        case '-':
            context->SetGuardOff();
            break;
        }
    }
    return "done";
}

// Throws the condition `name`; the call does not return.
// Serves r[native.calls.throw].
RexxMethod1(CSTRING, FxMethodThrow, CSTRING, name)
{
    context->Throw(name, NULLOBJECT, NULLOBJECT, NULLOBJECT);
    return "returned";
}

// Serves r[native.calls.raise].
RexxMethod1(CSTRING, FxMethodRaise, CSTRING, message)
{
    context->RaiseException1(Rexx_Error_Incorrect_method_user_defined, context->String(message));
    return "returned";
}

// ---------------------------------------------------------------------------------------------
// The package.

// Counts, in `.local`'s entry `SPECFIXTURE.LOADS`, how often the loader ran in this interpreter.
// Serves r[native.loading.once].
static void RexxEntry fixtureLoader(RexxThreadContext *context)
{
    RexxDirectoryObject local = context->GetLocalEnvironment();
    RexxObjectPtr previous = context->DirectoryAt(local, "SPECFIXTURE.LOADS");
    wholenumber_t count = 0;
    if (previous != NULLOBJECT)
    {
        context->ObjectToWholeNumber(previous, &count);
    }
    context->DirectoryPut(local, context->WholeNumberToObject(count + 1), "SPECFIXTURE.LOADS");
}

static RexxRoutineEntry fixtureRoutines[] =
{
    REXX_TYPED_ROUTINE(FxHello, FxHello),
    REXX_TYPED_ROUTINE(FxEcho, FxEcho),
    REXX_TYPED_ROUTINE(FxString, FxString),
    REXX_TYPED_ROUTINE(FxAdd, FxAdd),
    REXX_TYPED_ROUTINE(FxPositive, FxPositive),
    REXX_TYPED_ROUTINE(FxNonNegative, FxNonNegative),
    REXX_TYPED_ROUTINE(FxDouble, FxDouble),
    REXX_TYPED_ROUTINE(FxLogical, FxLogical),
    REXX_TYPED_ROUTINE(FxItems, FxItems),
    REXX_TYPED_ROUTINE(FxIsString, FxIsString),
    REXX_TYPED_ROUTINE(FxOptional, FxOptional),
    REXX_TYPED_ROUTINE(FxArgs, FxArgs),
    REXX_TYPED_ROUTINE(FxName, FxName),
    REXX_TYPED_ROUTINE(FxNothing, FxNothing),
    REXX_TYPED_ROUTINE(FxRaise, FxRaise),
    REXX_TYPED_ROUTINE(FxRaiseNumber, FxRaiseNumber),
    REXX_TYPED_ROUTINE(FxRaiseTwo, FxRaiseTwo),
    REXX_TYPED_ROUTINE(FxCondition, FxCondition),
    REXX_TYPED_ROUTINE(FxConditionObject, FxConditionObject),
    REXX_TYPED_ROUTINE(FxSend, FxSend),
    REXX_TYPED_ROUTINE(FxDiscard, FxDiscard),
    REXX_TYPED_ROUTINE(FxSendEntry, FxSendEntry),
    REXX_TYPED_ROUTINE(FxSendScoped, FxSendScoped),
    REXX_TYPED_ROUTINE(FxThrow, FxThrow),
    REXX_TYPED_ROUTINE(FxThrowObject, FxThrowObject),
    REXX_TYPED_ROUTINE(FxThrowObjectRaise, FxThrowObjectRaise),
    REXX_TYPED_ROUTINE(FxSendKeep, FxSendKeep),
    REXX_TYPED_ROUTINE(FxConditionRc, FxConditionRc),
    REXX_TYPED_ROUTINE(FxConditionCode, FxConditionCode),
    REXX_TYPED_ROUTINE(FxConditionPut, FxConditionPut),
    REXX_TYPED_ROUTINE(FxNewArray, FxNewArray),
    REXX_TYPED_ROUTINE(FxRequest, FxRequest),
    REXX_TYPED_ROUTINE(FxCallRoutine, FxCallRoutine),
    REXX_TYPED_ROUTINE(FxCallCondition, FxCallCondition),
    REXX_TYPED_ROUTINE(FxStillLives, FxStillLives),
    REXX_TYPED_ROUTINE(FxSetVar, FxSetVar),
    REXX_TYPED_ROUTINE(FxGetVar, FxGetVar),
    REXX_TYPED_ROUTINE(FxDropVar, FxDropVar),
    REXX_TYPED_ROUTINE(FxNumeric, FxNumeric),
    REXX_TYPED_ROUTINE(FxOnThread, FxOnThread),
    REXX_TYPED_ROUTINE(FxOnThreadIdle, FxOnThreadIdle),
    REXX_TYPED_ROUTINE(FxOnThreadJoin, FxOnThreadJoin),
    REXX_TYPED_ROUTINE(FxInstance, FxInstance),
    REXX_TYPED_ROUTINE(FxAddHandler, FxAddHandler),
    REXX_TYPED_ROUTINE(FxAddWriter, FxAddWriter),
    REXX_TYPED_ROUTINE(FxHaltAll, FxHaltAll),
    REXX_TYPED_ROUTINE(FxHaltThis, FxHaltThis),
    REXX_TYPED_ROUTINE(FxInterrupt, FxInterrupt),
    REXX_CLASSIC_ROUTINE(FxClassicJoin, FxClassicJoin),
    REXX_CLASSIC_ROUTINE(FxClassicFail, FxClassicFail),
    REXX_CLASSIC_ROUTINE(FxClassicNone, FxClassicNone),
    REXX_CLASSIC_ROUTINE(FxClassicInterrupt, FxClassicInterrupt),
    // Two rows whose names differ only in case.
    REXX_TYPED_ROUTINE(FxTwin, FxTwinFirst),
    REXX_TYPED_ROUTINE(FXTWIN, FxTwinSecond),
    REXX_LAST_ROUTINE()
};

static RexxMethodEntry fixtureMethods[] =
{
    REXX_METHOD(FxSelf, FxSelf),
    REXX_METHOD(FxMessage, FxMessage),
    REXX_METHOD(GetFxPartial, GetFxPartial),
    REXX_METHOD(FxScope, FxScope),
    REXX_METHOD(FxObjSet, FxObjSet),
    REXX_METHOD(FxObjGet, FxObjGet),
    REXX_METHOD(FxSteps, FxSteps),
    REXX_METHOD(FxMethodRaise, FxMethodRaise),
    REXX_METHOD(FxMethodThrow, FxMethodThrow),
    REXX_METHOD(FxMethodInterrupt, FxMethodInterrupt),
    REXX_LAST_METHOD()
};

static RexxPackageEntry fixture_package_entry =
{
    STANDARD_PACKAGE_HEADER
    REXX_INTERPRETER_4_0_0,
    "specfixture",
    "1.0.0",
    fixtureLoader,
    NULL,
    fixtureRoutines,
    fixtureMethods
};

OOREXX_GET_PACKAGE(fixture);

#elif defined(SPEC_FIXTURE_NEWER)

// Records whether the loader of a version-refused package was called.
// Serves r[native.loading.version].
static void RexxEntry newerLoader(RexxThreadContext *context)
{
    context->DirectoryPut(context->GetLocalEnvironment(), context->True(), "SPECNEWER.LOADED");
}

// Serves r[native.loading.version].
RexxRoutine0(CSTRING, FxNewer)
{
    return "newer";
}

static RexxRoutineEntry newerRoutines[] =
{
    REXX_TYPED_ROUTINE(FxNewer, FxNewer),
    REXX_LAST_ROUTINE()
};

// Requires a newer interpreter. If its loader runs, it sets SPECNEWER.LOADED in .local.
// Serves r[native.loading.version].
static RexxPackageEntry newer_package_entry =
{
    STANDARD_PACKAGE_HEADER
    0x7f000000,
    "specnewer",
    "1.0.0",
    newerLoader,
    NULL,
    newerRoutines,
    NULL
};

OOREXX_GET_PACKAGE(newer);

#elif defined(SPEC_FIXTURE_RAISING)

// Raises SYNTAX 93.900 with the message `raising loader`.
// Serves r[dir.routine.registered.entry].
static void RexxEntry raisingLoader(RexxThreadContext *context)
{
    context->RaiseException1(Rexx_Error_Incorrect_method_user_defined,
                             context->String("raising loader"));
}

static RexxRoutineEntry raisingRoutines[] =
{
    REXX_CLASSIC_ROUTINE(FxClassicJoin, FxClassicJoin),
    REXX_LAST_ROUTINE()
};

static RexxPackageEntry raising_package_entry =
{
    STANDARD_PACKAGE_HEADER
    REXX_INTERPRETER_4_0_0,
    "specraising",
    "1.0.0",
    raisingLoader,
    NULL,
    raisingRoutines,
    NULL
};

OOREXX_GET_PACKAGE(raising);

#elif defined(SPEC_FIXTURE_CALLING)

// Calls the library routine `procedure` of a package it makes, with the one argument `argument`,
// and leaves its answer, or the code of a condition it raised, in `.local` under `entry`. The
// package has the name `entry`, as a second one loaded under a name would be the first again.
static void callFromLoader(RexxThreadContext *context, const char *procedure, const char *argument,
                           const char *entry)
{
    char source[100];
    int length = snprintf(source, sizeof source, "::routine r public external 'LIBRARY %s'\n",
                          procedure);
    RexxPackageObject package = context->LoadPackageFromData(entry, source, (size_t)length);
    RexxObjectPtr routine = context->DirectoryAt(context->GetPackagePublicRoutines(package), "R");
    RexxObjectPtr answer = context->CallRoutine(
        (RexxRoutineObject)routine, context->ArrayOfOne(context->String(argument)));
    if (context->CheckCondition())
    {
        RexxCondition condition;
        context->DecodeConditionInfo(context->GetConditionInfo(), &condition);
        context->ClearCondition();
        answer = context->WholeNumberToObject(condition.code);
    }
    context->DirectoryPut(context->GetLocalEnvironment(), answer, entry);
}

// Serves r[native.calls.no-caller].
static void RexxEntry callingLoader(RexxThreadContext *context)
{
    callFromLoader(context, "rxmath RxCalcSqrt", "2", "SPECCALLING.SQRT");
    callFromLoader(context, "rexxutil SysStemSort", "x.", "SPECCALLING.STEM");
}

static RexxRoutineEntry callingRoutines[] =
{
    REXX_CLASSIC_ROUTINE(FxClassicJoin, FxClassicJoin),
    REXX_LAST_ROUTINE()
};

static RexxPackageEntry calling_package_entry =
{
    STANDARD_PACKAGE_HEADER
    REXX_INTERPRETER_4_0_0,
    "speccalling",
    "1.0.0",
    callingLoader,
    NULL,
    callingRoutines,
    NULL
};

OOREXX_GET_PACKAGE(calling);

#elif !defined(SPEC_FIXTURE_CLASSIC)
#error "define one of SPEC_FIXTURE_PACKAGE, SPEC_FIXTURE_CLASSIC, SPEC_FIXTURE_NEWER, SPEC_FIXTURE_RAISING or SPEC_FIXTURE_CALLING"
#endif
