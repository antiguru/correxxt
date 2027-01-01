// Native-created buffers with the same bytes must acquire fresh executable
// objects and package state in every interpreter, even after retaining a parse.
#include "oorexxapi.h"
#include <cstdio>
#include <cstring>
#include <cstdlib>

static void check(bool ok, const char *what)
{
    if (!ok)
    {
        fprintf(stderr, "%s\n", what);
        exit(2);
    }
}

static RexxRoutineObject routine(RexxThreadContext *context, const char *name, const char *source)
{
    auto result = context->NewRoutine(name, source, strlen(source));
    check(result && !context->CheckCondition(), "NewRoutine");
    return result;
}

static void equal(RexxThreadContext *context, RexxObjectPtr object, const char *expected)
{
    if (!object || context->CheckCondition())
    {
        RexxCondition info{};
        if (context->CheckCondition())
            context->DecodeConditionInfo(context->GetConditionInfo(), &info);
        fprintf(stderr, "wanted %s, condition %lld\n", expected, (long long)info.code);
        exit(2);
    }
    const char *got = context->ObjectToStringValue(object);
    if (!got || strcmp(got, expected))
    {
        fprintf(stderr, "got %s wanted %s\n", got ? got : "(null)", expected);
        exit(3);
    }
}

int main()
{
    RexxInstance *anchor;
    RexxThreadContext *anchorContext;
    check(RexxCreateInterpreter(&anchor, &anchorContext, nullptr), "anchor");
    const char *nameSource = "return .context~package~name";
    const char *withClass = R"rexx(return .cacheClass~next
::class cacheClass
::method init class
expose count
count = 0
::method next class
expose count
count = count + 1
return count)rexx";
    const char *withPackage = R"rexx(.local~cache_prologue = .local~cache_prologue + 1
::class cachePkg public
::method value class
return 47)rexx";
    for (int i = 0; i < 4; ++i)
    {
        RexxInstance *instance;
        RexxThreadContext *context;
        check(RexxCreateInterpreter(&instance, &context, nullptr), "create");
        auto first = routine(context, "buffer-one", nameSource);
        auto other = routine(context, "buffer-two", nameSource);
        equal(context, context->CallRoutine(first, NULLOBJECT), "buffer-one");
        equal(context, context->CallRoutine(other, NULLOBJECT), "buffer-two");
        for (int j = 0; j < 3; ++j)
        {
            auto withState = routine(context, "class-buffer", withClass);
            equal(context, context->CallRoutine(withState, NULLOBJECT), "1");
        }
        auto method = context->NewMethod("buffer-m", nameSource, strlen(nameSource));
        check(method && !context->CheckCondition(), "NewMethod");
        auto useMethod = routine(context, "use-method", R"rexx(use arg m
 t = .object~subclass('cached-method-class')
 t~define('cache', m)
 return t~new~cache)rexx");
        equal(context, context->CallRoutine(useMethod, context->ArrayOfOne(method)), "buffer-m");
        auto init = routine(context, "set-local", ".local~cache_prologue=0; return 0");
        equal(context, context->CallRoutine(init, NULLOBJECT), "0");
        auto package = context->LoadPackageFromData("cache-pkg", withPackage, strlen(withPackage));
        check(package && !context->CheckCondition(), "LoadPackageFromData");
        auto klass = context->FindPackageClass(package, "CACHEPKG");
        check(klass, "package class");
        equal(context, context->SendMessage0(klass, "VALUE"), "47");
        auto state = routine(context, "get-local", "return .local~cache_prologue");
        equal(context, context->CallRoutine(state, NULLOBJECT), "1");
        // A changed buffer under the same package name does not install again.
        const char *bad = "return (";
        check(context->LoadPackageFromData("cache-pkg", bad, strlen(bad)) == package,
              "the instance's requires cache keeps the first package");
        check(!context->CheckCondition(), "package cache does not parse the new bytes");
        check(!context->NewRoutine("bad-buffer", bad, strlen(bad)) && context->CheckCondition(),
              "malformed routine");
        context->ClearCondition();
        auto traced = routine(context, "trace-buffer", "use arg toggle; if toggle then trace r; return 7");
        equal(context, context->CallRoutine(traced, context->ArrayOfOne(context->WholeNumber(i == 2))), "7");
        // Populate the same exact source under two names before tracing
        // either. The announced name comes from the parsed synthetic directive.
        const char *traceSource = "return 11\n::options trace r";
        auto traceOne = routine(context, "trace-one", traceSource);
        auto traceTwo = routine(context, "trace-two", traceSource);
        if (i == 2)
        {
            equal(context, context->CallRoutine(traceOne, NULLOBJECT), "11");
            equal(context, context->CallRoutine(traceTwo, NULLOBJECT), "11");
        }
        auto changed = routine(context, "buffer-one", "return 'changed'");
        equal(context, context->CallRoutine(changed, NULLOBJECT), "changed");
        instance->Terminate();
    }
    anchor->Terminate();
    puts("native buffer semantics ok");
}
