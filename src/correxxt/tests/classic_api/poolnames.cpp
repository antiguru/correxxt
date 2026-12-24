// A classic routine that answers one RexxVariablePool request of its caller's variables: the code
// of the request, a letter and a name in, the return code, shvret and the value fetched out.
#include <stdio.h>
#include <string.h>
#include "oorexxapi.h"

static size_t REXXENTRY Pool(const char *, size_t, PCONSTRXSTRING arguments, const char *,
                             PRXSTRING answer)
{
    static const struct { char letter; unsigned char code; } requests[] = {
        { 'f', RXSHV_FETCH }, { 'F', RXSHV_SYFET }, { 's', RXSHV_SET },
        { 'S', RXSHV_SYSET }, { 'd', RXSHV_DROPV }, { 'D', RXSHV_SYDRO },
    };
    char fetched[64] = "";
    SHVBLOCK block;
    memset(&block, 0, sizeof block);
    for (const auto &request : requests)
        if (request.letter == arguments[0].strptr[0])
            block.shvcode = request.code;
    block.shvname.strptr = (char *)arguments[1].strptr;
    block.shvname.strlength = block.shvnamelen = arguments[1].strlength;
    bool set = block.shvcode == RXSHV_SET || block.shvcode == RXSHV_SYSET;
    block.shvvalue.strptr = set ? (char *)"new" : fetched;
    block.shvvalue.strlength = set ? 3 : sizeof fetched;
    block.shvvaluelen = set ? 3 : sizeof fetched;
    int code = RexxVariablePool(&block);
    answer->strlength = snprintf(answer->strptr, answer->strlength, "%d/%d", code, block.shvret);
    if (!set)
        answer->strlength += snprintf(answer->strptr + answer->strlength, 80, " %.*s",
                                      (int)block.shvvalue.strlength, block.shvvalue.strptr);
    return 0;
}

static RexxRoutineEntry routines[] = { REXX_CLASSIC_ROUTINE(Pool, Pool), REXX_LAST_ROUTINE() };
static RexxPackageEntry package = {
    STANDARD_PACKAGE_HEADER REXX_INTERPRETER_4_0_0, "poolnames", "1.0", NULL, NULL, routines, NULL
};

int main(int, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    RexxInstance *instance;
    RexxThreadContext *thread;
    RexxLibraryPackage library = { "poolnames", &package };
    RexxOption options[2];
    options[0].optionName = REGISTER_LIBRARY;
    options[0].option = (POINTER)&library;
    options[1].optionName = NULL;
    if (!RexxCreateInterpreter(&instance, &thread, options))
        return 1;
    thread->CallProgram(argv[1], NULL);
    bool raised = thread->CheckCondition();
    instance->Terminate();
    return raised ? 2 : 0;
}
