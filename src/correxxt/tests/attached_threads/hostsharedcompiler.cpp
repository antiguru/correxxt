// A retained package's immutable compiler artifacts may cross instances. The
// instances' class, literal, source identity, conditions and trace state may not.
#include <atomic>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include "oorexxapi.h"

static std::atomic<RexxInstance *> active{nullptr};

static size_t REXXENTRY switchtrace(CSTRING, size_t, CONSTRXSTRING *, CSTRING, RXSTRING *result)
{
    active.load()->SetTrace(1);
    result->strlength = 0;
    return 0;
}

static void write_file(const std::filesystem::path &name, const char *text)
{
    FILE *file = fopen(name.c_str(), "w");
    fputs(text, file);
    fclose(file);
}

static void stage(const char *folder)
{
    std::filesystem::create_directory(folder);
    write_file(std::filesystem::path(folder) / "driver.rex", R"rexx(parse arg toggle fail
parse source . . driverPath
say 'DRIVER' driverPath
call probe toggle, fail
return
::requires 'same.cls'
)rexx");
    write_file(std::filesystem::path(folder) / "same.cls", R"rexx(::routine probe public
use strict arg toggle, fail
parse source . . from
say 'PACKAGE-SOURCE' from
say 'PACKAGE-NAME' .context~package~name
say 'CLASS-STATE' .memoProbe~next
say 'CONSTANT' .memoProbe~literal
x=10
if toggle then call SWITCHTRACE
interpret "x = x + 3; parse value 'ab cd' with xx yy"
say 'FRAGMENT' x xx yy
if fail then x = 1 / 0
return x
::class memoProbe
::method init class
expose count
count=0
::method next class
expose count
count=count+1
return count
::method literal class
return 'a literal too long to be inline'
)rexx");
}

static int run(const char *path, bool trace, bool fail)
{
    RexxInstance *instance;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, nullptr))
    {
        return 1;
    }
    active.store(instance);
    auto args = context->NewArray(1);
    char options[8];
    snprintf(options, sizeof options, "%d %d", trace, fail);
    context->ArrayPut(args, context->NewStringFromAsciiz(options), 1);
    context->CallProgram(path, args);
    bool caught = context->CheckCondition();
    if (caught)
    {
        RexxCondition info{};
        context->DecodeConditionInfo(context->GetConditionInfo(), &info);
        printf("CONDITION %lld %zu %s\n", (long long)info.code, info.position,
               info.program ? context->StringData(info.program) : "(none)");
        fflush(stdout);
        context->ClearCondition();
    }
    instance->Terminate();
    active.store(nullptr);
    return caught == fail ? 0 : 2;
}

int main()
{
    stage("A");
    stage("B");
    if (RexxRegisterFunctionExe("SWITCHTRACE", (REXXPFN)switchtrace) != 0)
    {
        return 3;
    }
    RexxInstance *anchor;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&anchor, &context, nullptr))
    {
        return 4;
    }
    for (int i = 0; i < 4; ++i)
    {
        auto path = std::filesystem::absolute(i < 2 ? "A/driver.rex" : "B/driver.rex");
        int rc = run(path.c_str(), i == 1, i == 1 || i == 2);
        if (rc != 0)
        {
            return rc;
        }
    }
    anchor->Terminate();
    return 0;
}
