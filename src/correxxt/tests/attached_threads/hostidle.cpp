// An embedding host creates an idle instance, and later uses its root and
// an attached thread's context. Linux exposes the pool's thread names.
#include <chrono>
#include <cstdio>
#include <cstring>
#include <dirent.h>
#include <set>
#include <string>
#include <thread>
#include "oorexxapi.h"

static bool pool_workers(std::set<std::string> &workers)
{
    DIR *tasks = opendir("/proc/self/task");
    if (tasks == nullptr)
        return false;
    while (dirent *task = readdir(tasks))
    {
        if (task->d_name[0] == '.')
            continue;
        char path[512];
        snprintf(path, sizeof path, "/proc/self/task/%s/comm", task->d_name);
        FILE *comm = fopen(path, "r");
        if (comm == nullptr)
            continue;
        char name[32] = {};
        if (fgets(name, sizeof name, comm) && strcmp(name, "rexx-pool\n") == 0)
            workers.insert(task->d_name);
        fclose(comm);
    }
    closedir(tasks);
    return true;
}

static bool no_new_worker(const std::set<std::string> &before)
{
    std::set<std::string> after;
    if (!pool_workers(after))
        return false;
    for (const auto &worker : after)
        if (before.count(worker) == 0)
            return false;
    return true;
}

static bool new_idle(RexxInstance **instance, RexxThreadContext **root, bool settle = false)
{
    std::set<std::string> before;
    if (!pool_workers(before) || !RexxCreateInterpreter(instance, root, nullptr))
        return false;
    bool idle = no_new_worker(before);
    if (idle && settle)
    {
        // Cross several 24 ms scheduler slices: a root that starts a
        // worker late is no more lazy than one that starts it immediately.
        std::this_thread::sleep_for(std::chrono::milliseconds(120));
        idle = no_new_worker(before);
    }
    if (!idle)
        (*instance)->Terminate();
    return idle;
}

static bool root_answers(RexxThreadContext *root)
{
    RexxStringObject text = root->NewStringFromAsciiz("root");
    return text != nullptr && strcmp(root->StringData(text), "root") == 0;
}

// Root data members and a pure guest call do not require a vacancy server.
static bool root_without_worker(RexxThreadContext *root)
{
    std::set<std::string> before;
    if (!pool_workers(before) || !root_answers(root))
        return false;
    const char *source = "return 6 * 7";
    RexxRoutineObject routine = root->NewRoutine("root", source, strlen(source));
    if (routine == nullptr)
        return false;
    RexxObjectPtr value = root->CallRoutine(routine, NULLOBJECT);
    if (value == nullptr || strcmp(root->ObjectToStringValue(value), "42") != 0)
        return false;
    std::this_thread::sleep_for(std::chrono::milliseconds(120));
    return no_new_worker(before);
}

// A guest activity must still run even while no host callback is active.
// It waits for a file created only after CallRoutine has returned; the
// host then waits for its answer without calling the interpreter.
static bool async_while_idle(RexxThreadContext *root)
{
    const char *go = "hostidle-go", *done = "hostidle-done";
    remove(go);
    remove(done);
    const char *source =
        "m = .worker~new~start('work'); return 'started'\n"
        "::class worker\n"
        "::method work\n"
        "  do while \\.File~new('hostidle-go')~exists\n"
        "    call SysSleep 0.02\n"
        "  end\n"
        "  call lineout 'hostidle-done', 'done'\n"
        "  call lineout 'hostidle-done'\n";
    RexxRoutineObject routine = root->NewRoutine("asyncroot", source, strlen(source));
    if (routine == nullptr)
        return false;
    RexxObjectPtr value = root->CallRoutine(routine, NULLOBJECT);
    if (value == nullptr || strcmp(root->ObjectToStringValue(value), "started") != 0)
        return false;
    FILE *file = fopen(go, "w");
    if (file == nullptr)
        return false;
    fclose(file);
    bool answered = false;
    for (int attempt = 0; attempt < 250; ++attempt)
    {
        file = fopen(done, "r");
        if (file != nullptr)
        {
            char answer[16] = {};
            answered = fgets(answer, sizeof answer, file) != nullptr && strcmp(answer, "done\n") == 0;
            fclose(file);
            if (answered)
                break;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
    // Keep the gate present until Terminate joins the started activity.
    // If the witness fails, the caller exits promptly instead of leaving
    // a guest blocked forever on a file we just removed.
    return answered;
}

static bool attached_answers(RexxInstance *instance)
{
    bool answered = false;
    std::thread caller([&] {
        RexxThreadContext *attached = nullptr;
        if (!instance->AttachThread(&attached))
            return;
        RexxStringObject value = attached->NewStringFromAsciiz("attached");
        answered = value != nullptr && strcmp(attached->StringData(value), "attached") == 0;
        attached->DetachThread();
    });
    caller.join();
    return answered;
}

// In a fresh host, the first worker stays in the pool even after it
// returns the baton. Check for it while the program is still running.
static thread_local bool caller = false;

static size_t REXXENTRY whereami(const char *, size_t count, PCONSTRXSTRING args, const char *,
                                 PRXSTRING result)
{
    std::set<std::string> workers;
    if (!pool_workers(workers))
        return 1;
    const char *place = !caller ? "other" : workers.empty() ? "caller alone" : "caller";
    if (count != 0)
    {
        if (count != 1 || args[0].strlength != 1 || args[0].strptr[0] != '0')
            return 1;
        place = caller ? "caller 0" : "other 0";
    }
    strcpy(result->strptr, place);
    result->strlength = strlen(place);
    return 0;
}

static int affinity(const char *entry, const char *program)
{
    caller = true;
    if (RexxRegisterFunctionExe("WHEREAMI", (REXXPFN)whereami))
        return 9;
    if (strcmp(entry, "RexxStart") == 0)
    {
        short code = 0;
        int status = RexxStart(0, nullptr, program, nullptr, "CMD", RXCOMMAND, nullptr, &code, nullptr);
        return status ? 10 : code;
    }
    RexxInstance *instance;
    RexxThreadContext *root;
    if (strcmp(entry, "CallProgram") != 0 || !RexxCreateInterpreter(&instance, &root, nullptr))
        return 11;
    root->CallProgram(program, root->NewArray(0));
    bool failed = root->CheckCondition();
    if (failed)
        root->DisplayCondition();
    instance->Terminate();
    return failed ? 12 : 0;
}

int main(int argc, char **argv)
{
    if (argc == 3)
        return affinity(argv[1], argv[2]);
    RexxInstance *instance = nullptr;
    RexxThreadContext *root = nullptr;
    // An instance that is never used, and does not need a worker at all.
    if (!new_idle(&instance, &root, true))
        return 2;
    puts("idle instance has no pool worker");
    instance->Terminate();

    // The first callback may be through the root context or on an
    // attached thread. Each instance acquires no worker before either.
    if (!new_idle(&instance, &root))
        return 4;
    bool root_first = root_without_worker(root);
    if (!root_first)
    {
        instance->Terminate();
        return 5;
    }
    puts("root context answers without a pool worker");
    if (!async_while_idle(root))
        return 8;
    bool attached = attached_answers(instance);
    instance->Terminate();
    remove("hostidle-go");
    remove("hostidle-done");
    if (!attached)
        return 8;
    puts("started activity progresses while host is idle");
    if (!new_idle(&instance, &root))
        return 6;
    bool attached_first = attached_answers(instance) && root_answers(root);
    instance->Terminate();
    if (!attached_first)
        return 7;
    puts("attached context answers");
}
