import sys
s = open(sys.argv[1]).read()
old = s[s.index("    int status = 1;\n    waitpid(child, &status, 0);\n    return status == 0;"):]
old = old[:old.index("return status == 0;") + len("return status == 0;")]
new = '''    if (child < 0) {
        printf("fork: %s\\n", strerror(errno)); fflush(stdout);
        return false;
    }
    int status = 1;
    for (int i = 0; ; i++) {
        pid_t got = waitpid(child, &status, WNOHANG);
        if (got == child) break;
        if (got < 0) { printf("waitpid: %s\\n", strerror(errno)); fflush(stdout); return false; }
        if (i == 1500 || i == 3500) {
            char text[400];
            snprintf(text, sizeof text, "sample %d 1 -file $RUNNER_TEMP/$LABEL.child.%d.sample > /dev/null 2> $RUNNER_TEMP/said || cat $RUNNER_TEMP/said; ls $RUNNER_TEMP | grep -c sample", (int)child, (int)child);
            printf("child %d takes long\\n", (int)child); fflush(stdout);
            (void)!system(text);
        }
        usleep(1000);
    }
    if (status != 0) { printf("child %d: exit %d signal %d\\n", (int)child, WEXITSTATUS(status), WTERMSIG(status)); fflush(stdout); }
    return status == 0;'''
s = s.replace(old, new, 1).replace("#include <atomic>", "#include <atomic>\n#include <cerrno>", 1)
old = s[s.index("    return RexxStart(0, NULL"):]
old = old[:old.index(";") + 1]
new = '''    result.strlength = 0;
    int called = RexxStart(0, NULL, "forked", program, "SYSTEM", RXFUNCTION, NULL, &code, &result);
    if (called == 0 && result.strlength == strlen(run.expected) && memcmp(result.strptr, run.expected, result.strlength) == 0)
        return true;
    printf("pid %d: call %d, code %d, result %d '%.*s'\\n", (int)getpid(), called, code, (int)result.strlength, (int)result.strlength, result.strptr);
    fflush(stdout);
    return false;'''
s = s.replace(old, new, 1)
print(s)
