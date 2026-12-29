/* A host started as root that may drop to another user before it uses the
   service: drop.c LIBRARY MODE UID, MODE "drop" or "stay". */
#include <dlfcn.h>
#include <grp.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#ifdef __APPLE__
#define MARK() issetugid()
#else
#define MARK() -1
#endif
typedef int (*Register)(const char *, const char *, const char *);
typedef int (*Deregister)(const char *);
int main(int argc, char **argv) {
    if (argc < 4) return 2;
    unsigned id = (unsigned)strtoul(argv[3], 0, 10);
    printf("start uid=%d euid=%d mark=%d\n", (int)getuid(), (int)geteuid(), MARK());
    if (argv[2][0] == 'r') {
        if (setgid(0) || setuid(0)) { perror("raise"); return 6; }
    }
    if (argv[2][0] == 'd') {
        if (setgroups(0, 0) || setgid(id) || setuid(id)) { perror("drop"); return 5; }
    }
    printf("now uid=%d euid=%d gid=%d egid=%d mark=%d\n", (int)getuid(), (int)geteuid(),
           (int)getgid(), (int)getegid(), MARK());
    void *lib = dlopen(argv[1], RTLD_NOW);
    if (!lib) { printf("load failed %s\n", dlerror()); return 3; }
    Register reg = (Register)dlsym(lib, "RexxRegisterFunctionDll");
    Deregister dereg = (Deregister)dlsym(lib, "RexxDeregisterFunction");
    if (!reg || !dereg) { printf("no symbol\n"); return 4; }
    printf("register %d\n", reg("C4ZQPROBE", "c4zqlib", "c4zqproc"));
    dereg("C4ZQPROBE");
    return 0;
}
