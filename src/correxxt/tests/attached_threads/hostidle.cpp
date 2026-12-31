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

int main()
{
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
    bool root_first = root_answers(root) && attached_answers(instance);
    instance->Terminate();
    if (!root_first)
        return 5;
    puts("root context answers");
    if (!new_idle(&instance, &root))
        return 6;
    bool attached_first = attached_answers(instance) && root_answers(root);
    instance->Terminate();
    if (!attached_first)
        return 7;
    puts("attached context answers");
}
