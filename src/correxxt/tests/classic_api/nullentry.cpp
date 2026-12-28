// Registers a function, a subcommand handler and an exit handler with a NULL entry point, a NULL
// library, a NULL procedure name and none of them NULL, and prints what each registration and a
// query after it answer.
#include <stdio.h>
#include <rexx.h>
int main() {
    setvbuf(stdout, NULL, _IONBF, 0);
    const char *cases[4][3] = {{"entry point", NULL, NULL},
                               {"library", NULL, "proc"},
                               {"procedure", "lib", NULL},
                               {"none", "lib", "proc"}};
    const char *kinds[3] = {"function", "subcommand", "exit"};
    for (int kind = 0; kind < 3; kind++) {
        printf("%s:", kinds[kind]);
        for (int i = 0; i < 4; i++) {
            const char *library = cases[i][1];
            const char *procedure = cases[i][2];
            unsigned short flag = 0;
            int answer;
            int query;
            if (kind == 0) {
                answer = i == 0 ? RexxRegisterFunctionExe("NULLENTRY", NULL)
                                : RexxRegisterFunctionDll("NULLENTRY", library, procedure);
                query = RexxQueryFunction("NULLENTRY");
            } else if (kind == 1) {
                answer = i == 0 ? RexxRegisterSubcomExe("NULLENTRY", NULL, NULL)
                                : RexxRegisterSubcomDll("NULLENTRY", library, procedure, NULL,
                                                        RXSUBCOM_DROPPABLE);
                query = RexxQuerySubcom("NULLENTRY", NULL, &flag, NULL);
            } else {
                answer = i == 0 ? RexxRegisterExitExe("NULLENTRY", NULL, NULL)
                                : RexxRegisterExitDll("NULLENTRY", library, procedure, NULL,
                                                      RXEXIT_DROPPABLE);
                query = RexxQueryExit("NULLENTRY", NULL, &flag, NULL);
            }
            printf(" %s %d %d", cases[i][0], answer, query);
        }
        printf("\n");
    }
    return 0;
}
