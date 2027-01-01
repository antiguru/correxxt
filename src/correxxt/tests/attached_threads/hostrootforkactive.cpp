// A foreign host forks while a native callback owns the parent's instance.
// The child must create a new instance without reaching inherited admission,
// heap or scheduler locks; the parent's admitted callback must still finish.
#include <oorexxapi.h>
#include <atomic>
#include <cstdio>
#include <cstring>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>

static std::atomic<bool> entered(false), release_body(false);
RexxRoutine0(int, Hold)
{
    entered = true;
    while (!release_body) std::this_thread::yield();
    return 42;
}
static RexxRoutineEntry routines[] = { REXX_TYPED_ROUTINE(Hold, Hold), REXX_LAST_ROUTINE() };
static RexxPackageEntry pkg = { STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0,
    "ForkActive", "1.0", nullptr, nullptr, routines, nullptr };

static bool answers(RexxThreadContext *c)
{
    const char *source = "return 6*7";
    auto r=c->NewRoutine("newchild",source,strlen(source));
    auto a=r?c->CallRoutine(r,NULLOBJECT):NULLOBJECT;
    return a && strcmp(c->ObjectToStringValue(a),"42")==0 && !c->CheckCondition();
}
int main(int argc, char **argv)
{
    alarm(30);
    const bool stale = argc > 1 && strcmp(argv[1],"stale")==0;
    RexxInstance *instance=nullptr;
    RexxThreadContext *root=nullptr;
    if (!RexxCreateInterpreter(&instance,&root,nullptr) || !root->RegisterLibrary("ForkActive",&pkg)) return 1;
    auto routine=root->NewRoutine("hold","return Hold()",13);
    if (!routine) return 2;
    bool child_ok=false;
    std::thread forker([&] {
        while (!entered) std::this_thread::yield();
        pid_t child=fork();
        if (child==0) {
            alarm(10);
            if (stale) {
                instance->Halt();
                instance->SetTrace(1);
                if (root->NewStringFromAsciiz("old") != NULLOBJECT) _exit(3);
                RexxThreadContext *old = root;
                if (instance->AttachThread(&old) || old != nullptr) _exit(6);
                root->HaltThread();
                root->SetThreadTrace(1);
                root->DetachThread();
                instance->Terminate();
            }
            RexxInstance *fresh=nullptr;
            RexxThreadContext *c=nullptr;
            if (!RexxCreateInterpreter(&fresh,&c,nullptr) || !answers(c)) _exit(4);
            fresh->Terminate();
            _exit(0);
        }
        if (child>0) {
            int status=0;
            waitpid(child,&status,0);
            child_ok=WIFEXITED(status) && WEXITSTATUS(status)==0;
            if (!child_ok) fprintf(stderr,"active child status %d\n",status);
        }
        release_body=true;
    });
    auto result=root->CallRoutine(routine,NULLOBJECT);
    forker.join();
    const bool parent_ok=result && strcmp(root->ObjectToStringValue(result),"42")==0 && answers(root);
    instance->Terminate();
    if (!parent_ok || !child_ok) return 5;
    puts("active fork: fresh child and blocked parent's native call both answered");
}
