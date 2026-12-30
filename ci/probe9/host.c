/* Loads the API library named by argv[1], registers a function and prints the return code. */
#include <stdio.h>
#ifdef _WIN32
#include <windows.h>
typedef int (__stdcall *Register)(const char *, const char *, const char *);
typedef int (__stdcall *Deregister)(const char *);
#else
#include <dlfcn.h>
typedef int (*Register)(const char *, const char *, const char *);
typedef int (*Deregister)(const char *);
#endif
int main(int argc, char **argv) {
    if (argc < 2) { printf("usage\n"); return 2; }
#ifdef _WIN32
    HMODULE lib = LoadLibraryExA(argv[1], NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
    if (!lib) { printf("load failed %lu\n", GetLastError()); return 3; }
    Register reg = (Register)GetProcAddress(lib, "RexxRegisterFunctionDll");
    Deregister dereg = (Deregister)GetProcAddress(lib, "RexxDeregisterFunction");
#else
    void *lib = dlopen(argv[1], RTLD_NOW);
    if (!lib) { printf("load failed %s\n", dlerror()); return 3; }
    Register reg = (Register)dlsym(lib, "RexxRegisterFunctionDll");
    Deregister dereg = (Deregister)dlsym(lib, "RexxDeregisterFunction");
#endif
    if (!reg) { printf("no symbol\n"); return 4; }
    printf("calling\n"); fflush(stdout);
    printf("%d\n", reg("PROBEF", "probelib", "probeproc"));
    if (dereg) dereg("PROBEF");
    fflush(stdout);
    return 0;
}
