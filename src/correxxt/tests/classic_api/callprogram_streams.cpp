// Each program or package prologue that an embedding runs on an instance's
// thread context has its own stream table, as ooRexx gives it: a program
// CallProgram runs reads a file from its start after LoadPackage's prologue,
// or an earlier CallProgram, read from the same file. A program shares its
// table with the ::REQUIRES prologues its install ran and with the programs
// it calls (#1615).
#include <stdio.h>
#include "oorexxapi.h"
int main() {
    RexxInstance *instance;
    RexxThreadContext *context;
    if (!RexxCreateInterpreter(&instance, &context, NULL)) {
        return 1;
    }
    if (context->LoadPackage("pkg.rex") == NULLOBJECT) {
        printf("c load failed\n");
    }
    context->CallProgram("prog.rex", NULLOBJECT);
    context->CallProgram("prog.rex", NULLOBJECT);
    context->CallProgram("req.rex", NULLOBJECT);
    context->CallProgram("caller.rex", NULLOBJECT);
    if (context->CheckCondition()) {
        printf("c condition\n");
    }
    fflush(stdout);
    instance->Terminate();
    return 0;
}
