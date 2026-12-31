// Fresh .local streams, monitors, SESSION wrappers and argument arrays belong
// to each embedding, including several that start from a process template.
#include <oorexxapi.h>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <thread>

static bool check(RexxThreadContext *context, const char *program,
                  const char *mode, const char *expected)
{
    RexxArrayObject args = context->ArrayOfOne(context->String(mode));
    RexxObjectPtr result = context->CallProgram(program, args);
    if (context->CheckCondition() || result == NULLOBJECT)
    {
        context->ClearCondition();
        fprintf(stderr, "condition in %s\n", mode);
        return false;
    }
    const char *text = context->ObjectToStringValue(result);
    if (context->CheckCondition() || text == nullptr || strcmp(text, expected) != 0)
    {
        fprintf(stderr, "%s got %s expected %s\n", mode,
                text == nullptr ? "(null)" : text, expected);
        return false;
    }
    return true;
}

static bool pair(const char *program, bool reversed)
{
    RexxInstance *a, *b;
    RexxThreadContext *ca, *cb;
    if (!RexxCreateInterpreter(&a, &ca, NULL)) return false;
    if (!RexxCreateInterpreter(&b, &cb, NULL))
    {
        a->Terminate();
        return false;
    }
    bool ok = check(ca, program, "check", "clean")
           && check(cb, program, "check", "clean")
           && check(ca, program, "mutate", "mutated")
           && check(cb, program, "check", "clean")
           && check(ca, program, "dirty", "dirty");
    if (reversed)
    {
        b->Terminate();
        ok = check(ca, program, "dirty", "dirty") && ok;
        a->Terminate();
    }
    else
    {
        a->Terminate();
        ok = check(cb, program, "check", "clean") && ok;
        b->Terminate();
    }
    return ok;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 1;
    RexxInstance *anchor;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&anchor, &context, NULL)) return 2;
    if (!pair(argv[1], false) || !pair(argv[1], true)) return 3;

    // Keep this small under the suite's address-space limit. Longer stress
    // runs are part of the performance experiment, not every PR's CI.
    std::atomic<unsigned> failures{0};
    std::thread workers[4];
    for (unsigned i = 0; i < 4; ++i)
    {
        workers[i] = std::thread([&, i] {
            for (unsigned j = 0; j < 4; ++j)
                if (!pair(argv[1], (i + j) % 2 != 0)) ++failures;
        });
    }
    for (auto &worker : workers) worker.join();
    anchor->Terminate();
    if (failures != 0)
    {
        fprintf(stderr, "%u failures\n", failures.load());
        return 4;
    }
    puts("independent canonical local objects: 18 pairs passed");
}
