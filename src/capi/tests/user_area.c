/* A user area handed to the classic registration calls, and the one a query fills, each end
 * where the caller's memory ends: the page after it can be neither read nor written, so a call
 * that touches more than two pointers' worth of bytes stops the program. Prints each area a
 * query answers, in hex, one line per registry. */
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
#include "rexx.h"

#define AREA (2 * sizeof(void *))

static RexxReturnCode REXXENTRY subcom(CONSTRXSTRING *command, unsigned short *flags,
                                       RXSTRING *result) {
    (void)command;
    (void)flags;
    (void)result;
    return 0;
}

static int REXXENTRY exit_handler(int function, int subfunction, PEXIT block) {
    (void)function;
    (void)subfunction;
    (void)block;
    return RXEXIT_NOT_HANDLED;
}

/* The last AREA bytes of a readable and writable page whose next page is neither. */
static char *before_a_guard_page(void) {
    long page = sysconf(_SC_PAGESIZE);
    char *pages = mmap(NULL, 2 * (size_t)page, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (pages == MAP_FAILED || mprotect(pages + page, (size_t)page, PROT_NONE) != 0) {
        perror("the guard page");
        return NULL;
    }
    return pages + page - AREA;
}

static void print_area(const char *registry, const char *area) {
    printf("%s", registry);
    for (size_t at = 0; at < AREA; at++) {
        printf(" %02x", (unsigned char)area[at]);
    }
    printf("\n");
}

int main(void) {
    char *given = before_a_guard_page();
    char *answered = before_a_guard_page();
    unsigned short flags = 0;
    if (given == NULL || answered == NULL) {
        return 2;
    }
    for (size_t at = 0; at < AREA; at++) {
        given[at] = (char)(0x10 + at);
    }
    if (RexxRegisterSubcomExe("GUARDED", (REXXPFN)subcom, given) != RXSUBCOM_OK) {
        return 3;
    }
    memset(answered, 0xaa, AREA);
    if (RexxQuerySubcom("GUARDED", NULL, &flags, answered) != RXSUBCOM_OK || flags != RXSUBCOM_ISREG) {
        return 4;
    }
    print_area("subcom", answered);
    for (size_t at = 0; at < AREA; at++) {
        given[at] = (char)(0x40 + at);
    }
    if (RexxRegisterExitExe("GUARDED", (REXXPFN)exit_handler, given) != RXEXIT_OK) {
        return 5;
    }
    memset(answered, 0xaa, AREA);
    flags = 0;
    if (RexxQueryExit("GUARDED", NULL, &flags, answered) != RXEXIT_OK || flags != RXEXIT_ISREG) {
        return 6;
    }
    print_area("exit", answered);
    return 0;
}
