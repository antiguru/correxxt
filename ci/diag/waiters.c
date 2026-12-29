// Whether a child of a fork can use a mutex or a condition variable that a thread of its parent
// waited for at the fork, where the thread that forked held the mutex.
#include <pthread.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t c = PTHREAD_COND_INITIALIZER;
static bool over, turn;
static long count;

static void *waits_mutex(void *n) {
    while (!__atomic_load_n(&over, __ATOMIC_RELAXED)) {
        pthread_mutex_lock(&m); count++; pthread_mutex_unlock(&m);
    }
    return n;
}
static void *waits_cond(void *n) {
    pthread_mutex_lock(&m);
    while (!over) pthread_cond_wait(&c, &m);
    pthread_mutex_unlock(&m);
    return n;
}
static void *contends(void *n) {
    for (int i = 0; i < 20000; i++) { pthread_mutex_lock(&m); count++; pthread_mutex_unlock(&m); }
    return n;
}
static void *turns(void *n) {
    bool mine = n != NULL;
    for (int i = 0; i < 2000; i++) {
        pthread_mutex_lock(&m);
        while (turn != mine) pthread_cond_wait(&c, &m);
        turn = !mine;
        pthread_cond_signal(&c);
        pthread_mutex_unlock(&m);
    }
    return n;
}
int main(int argc, char **argv) {
    bool cond = !strcmp(argv[1], "cond"), waiters = argv[2][0] != '0';
    int hung = 0, forks = 1500;
    pthread_t w[3];
    for (int i = 0; waiters && i < 3; i++) pthread_create(&w[i], NULL, cond ? waits_cond : waits_mutex, NULL);
    usleep(20000);
    for (int f = 0; f < forks; f++) {
        pthread_mutex_lock(&m);
        if (f % 2) usleep(20);
        pid_t child = fork();
        if (child == 0) {
            alarm(3);
            pthread_mutex_unlock(&m);
            pthread_t t[2];
            for (long i = 0; i < 2; i++) pthread_create(&t[i], NULL, cond ? turns : contends, (void *)i);
            for (int i = 0; i < 2; i++) pthread_join(t[i], NULL);
            _exit(0);
        }
        pthread_mutex_unlock(&m);
        int status;
        waitpid(child, &status, 0);
        hung += status != 0;
        if (hung == 10) { forks = f + 1; break; }
    }
    printf("%s, %s waiters: %d of %d children hung\n", argv[1], waiters ? "with" : "without", hung, forks); fflush(stdout);
    _exit(0);
}
