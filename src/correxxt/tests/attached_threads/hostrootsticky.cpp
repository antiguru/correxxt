#include <oorexxapi.h>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <thread>

int main(int argc, char **argv)
{
    RexxInstance *instance = nullptr;
    RexxThreadContext *root = nullptr;
    if (!RexxCreateInterpreter(&instance, &root, nullptr))
        return 1;
    if (argc > 1 && strcmp(argv[1], "idle") == 0)
    {
        std::atomic<bool> refused(false);
        std::thread foreign([&] { refused = root->NewStringFromAsciiz("x") == NULLOBJECT; });
        foreign.join();
        RexxCondition condition = {};
        if (root->CheckCondition())
            root->DecodeConditionInfo(root->GetConditionInfo(), &condition);
        printf("idle refused %d, condition %ld\n", int(refused.load()), (long)condition.code);
        root->ClearCondition();
        printf("after clear %d\n", int(root->CheckCondition()));
        instance->Terminate();
        return refused ? 0 : 3;
    }
    std::remove("root-sticky-ready");
    std::remove("root-sticky-done");
    const char *source =
        "call lineout 'root-sticky-ready', 'ready'; call stream "
        "'root-sticky-ready', 'c', 'close'; "
        "do while stream('root-sticky-done', 'c', 'query exists') = ''; "
        "call SysSleep .01; end; return 7";
    auto routine = root->NewRoutine("root-sticky", source, strlen(source));
    if (!routine) return 2;
    std::atomic<bool> refused(false), ready(false);
    std::thread foreign([&] {
        auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
        for (;;) {
            FILE *f = std::fopen("root-sticky-ready", "r");
            if (f) { std::fclose(f); ready = true; break; }
            if (std::chrono::steady_clock::now() > deadline) return;
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        refused = root->WholeNumberToObject(123) == NULLOBJECT;
        FILE *done = std::fopen("root-sticky-done", "w");
        if (done) std::fclose(done);
    });
    auto answer = root->CallRoutine(routine, NULLOBJECT);
    foreign.join();
    bool condition = root->CheckCondition();
    std::printf("ready %d, refused %d, answer %d, condition %d\n",
        int(ready.load()), int(refused.load()), answer != NULLOBJECT, condition);
    root->ClearCondition();
    std::printf("after clear %d\n", int(root->CheckCondition()));
    instance->Terminate();
    std::remove("root-sticky-ready");
    std::remove("root-sticky-done");
    return ready && refused ? 0 : 3;
}
