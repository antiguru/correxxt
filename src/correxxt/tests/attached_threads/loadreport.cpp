// A host that collects error reports through its RXSIO exit, for programs that don't come to run.
//
// Usage: loadreport. Prints each line the exit is given, shortened to what doesn't depend on the
// wording, and what each call answers. The last program's exit leaves the lines to the interpreter,
// which writes them to standard error.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <unistd.h>
#include "oorexxapi.h"

static thread_local bool calls_start = false;
static bool takes_lines = true;

static int REXXENTRY exit_called(int code, int subfunction, PEXIT block)
{
    if (code != RXSIO || subfunction != RXSIOTRC)
    {
        printf("exit %d\n", code);
        return RXEXIT_NOT_HANDLED;
    }
    std::string line = ((RXSIOTRC_PARM *)block)->rxsio_string.strptr;
    size_t end = line.compare(0, 6, "Error ") == 0 ? line.find_first_of(" :", 6) : line.size();
    printf("%s: %s\n", calls_start ? "caller" : "other", line.substr(0, end).c_str());
    return takes_lines ? RXEXIT_HANDLED : RXEXIT_NOT_HANDLED;
}

static RXSYSEXIT exits[] = {
    {(char *)"COLLECT", RXSIO}, {(char *)"COLLECT", RXINI}, {(char *)"COLLECT", RXTER}, {NULL, RXENDLST}};

static void start(const char *label, const char *name, const char *text, const char *argument)
{
    CONSTRXSTRING arguments[1];
    MAKERXSTRING(arguments[0], argument, argument == NULL ? 0 : strlen(argument));
    RXSTRING source[2] = {}, result = {};
    MAKERXSTRING(source[0], (char *)text, text == NULL ? 0 : strlen(text));
    short code = 77;
    int status = RexxStart(argument == NULL ? 0 : 1, arguments, name, text == NULL ? NULL : source, "CMD",
        RXCOMMAND, exits, &code, &result);
    if (source[1].strptr != NULL)
    {
        RexxFreeMemory(source[1].strptr);
    }
    printf("%s: %d %d\n", label, status, code);
}

int main()
{
    calls_start = true;
    setvbuf(stdout, NULL, _IONBF, 0);
    RexxRegisterExitExe("COLLECT", (REXXPFN)exit_called, NULL);
    start("runs", "good", "x = 1 / 0", NULL);
    start("does not translate", "bad", "say 1\nif then", NULL);
    start("a directive does not translate", "bad", "say 1\n::options nonesuch", NULL);
    start("not found", "nonesuch.rex", NULL, NULL);
    RXSTRING none[2] = {};
    short code = 77;
    int status = RexxStart(0, NULL, "nonesuch", none, "CMD", RXCOMMAND, exits, &code, NULL);
    printf("no such macro: %d %d\n", status, code);
    start("only translated", "bad", "if then", "//T");
    start("only translated, not found", "nonesuch.rex", NULL, "//T");

    char file[] = "/tmp/loadreport-XXXXXX";
    int descriptor = mkstemp(file);
    if (descriptor < 0 || write(descriptor, "if then", 7) != 7)
    {
        return 9;
    }
    printf("translated file: %d\n", RexxTranslateProgram(file, NULL, exits));
    if (ftruncate(descriptor, 0) != 0)
    {
        return 9;
    }
    printf("translated to nowhere: %d\n", RexxTranslateProgram(file, "/nonesuch/image", exits));
    close(descriptor);
    unlink(file);
    printf("translated, not found: %d\n", RexxTranslateProgram("nonesuch.rex", NULL, exits));

    takes_lines = false;
    start("left to the interpreter", "bad", "if then", NULL);
    return 0;
}
