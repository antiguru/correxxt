/* SPDX-License-Identifier: MIT OR Apache-2.0 */

/* Preloaded into `rexx` by `tests/signals.rs`: the first free of a block at
 * least REXX_TEST_SIGNAL_ON_FREE bytes long once `rexx` handles SIGINT sends
 * the process SIGINT, waits for the timer thread to post the halt, and only
 * then frees the block. So the halt is posted while a clause frees its long
 * data. The launcher's own frees, before the interpreter handles the signal,
 * are passed over. */
#define _GNU_SOURCE
#include <errno.h>
#include <malloc.h>
#include <signal.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

extern void __libc_free(void *block);

static size_t threshold;
static int fired;

static int handled(void) {
    struct sigaction now;
    return sigaction(SIGINT, 0, &now) == 0 && now.sa_handler != SIG_DFL
        && now.sa_handler != SIG_IGN;
}

__attribute__((constructor)) static void read_threshold(void) {
    const char *bytes = getenv("REXX_TEST_SIGNAL_ON_FREE");
    threshold = bytes ? strtoul(bytes, 0, 10) : 0;
}

void free(void *block) {
    if (block && threshold && malloc_usable_size(block) >= threshold && handled()
        && !__atomic_exchange_n(&fired, 1, __ATOMIC_SEQ_CST)) {
        kill(getpid(), SIGINT);
        struct timespec pause = {0, 300000000};
        while (nanosleep(&pause, &pause) == -1 && errno == EINTR) {
        }
    }
    __libc_free(block);
}
