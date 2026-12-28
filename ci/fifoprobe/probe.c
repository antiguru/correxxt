/* Timeline of what poll, a kqueue and read say about a FIFO whose writer writes and leaves. */
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/event.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <unistd.h>

static double t0;
static double now(void) { struct timeval tv; gettimeofday(&tv, NULL); return tv.tv_sec + tv.tv_usec / 1e6 - t0; }

static void writer(const char *path, int delay_open_ms) {
    usleep(delay_open_ms * 1000);
    int fd = open(path, O_WRONLY);
    usleep(500000);
    write(fd, "a line\nb li", 11);
    usleep(300000);
    close(fd);
    _exit(0);
}

static void look(const char *label, int fd, int kq, int doread) {
    struct pollfd p = {fd, POLLIN, 0};
    int pr = poll(&p, 1, 0);
    struct pollfd q = {kq, POLLIN, 0};
    int qr = poll(&q, 1, 0);
    struct kevent ev; struct timespec z = {0, 0};
    int kr = kevent(kq, NULL, 0, &ev, 1, &z);
    printf("%s %.2f poll(fifo)=%d rev=%#x poll(kq)=%d rev=%#x kevent=%d", label, now(), pr, p.revents, qr, q.revents, kr);
    if (kr > 0) printf(" flags=%#x(eof=%d) data=%ld fflags=%#x", ev.flags, !!(ev.flags & EV_EOF), (long)ev.data, ev.fflags);
    if (doread && ((pr > 0 && p.revents) || (kr > 0))) {
        char buf[64]; ssize_t n = read(fd, buf, sizeof buf);
        printf(" read=%zd errno=%d", n, n < 0 ? errno : 0);
    }
    printf("\n"); fflush(stdout);
}

static void run(const char *label, int nonblock_open, int writer_first) {
    char path[] = "/tmp/fifoprobe-XXXXXX"; mkstemp(path); unlink(path); mkfifo(path, 0600);
    t0 = 0; t0 = now();
    pid_t child = fork();
    if (child == 0) writer(path, writer_first ? 0 : 300);
    if (writer_first) usleep(100000);
    int fd = open(path, O_RDONLY | (nonblock_open ? O_NONBLOCK : 0));
    printf("%s opened %.2f fd=%d\n", label, now(), fd);
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
    int kq = kqueue();
    struct kevent ch; EV_SET(&ch, fd, EVFILT_READ, EV_ADD, 0, 0, NULL);
    int r = kevent(kq, &ch, 1, NULL, 0, NULL);
    printf("%s register=%d errno=%d\n", label, r, r < 0 ? errno : 0);
    for (int i = 0; i < 20; i++) { look(label, fd, kq, 1); usleep(100000); }
    /* A fresh kqueue after the end, as each read makes one. */
    int kq2 = kqueue(); EV_SET(&ch, fd, EVFILT_READ, EV_ADD, 0, 0, NULL); kevent(kq2, &ch, 1, NULL, 0, NULL);
    look("fresh", fd, kq2, 0);
    /* Blocking poll on the kqueue with a timeout, as the wait does. */
    struct pollfd q = {kq2, POLLIN, 0};
    double before = now(); int qr = poll(&q, 1, 1000);
    printf("%s blocking poll(kq) after end=%d rev=%#x took %.2f\n", label, qr, q.revents, now() - before);
    waitpid(child, NULL, 0); close(fd); unlink(path);
}

int main(void) {
    run("A-block-open", 0, 0);
    run("B-nonblock-open-before-writer", 1, 0);
    run("C-nonblock-open-after-writer", 1, 1);
    return 0;
}
