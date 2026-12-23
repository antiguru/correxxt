// RexxStart of the program the first argument names while another thread calls RexxSetHalt
// naming RexxStart's thread 300 ms in, when the program waits in CHARS on a named pipe
// (`r[bif.chars.transient]`). The halt does not end that wait: the program is halted once a
// character arrives.
#include <stdio.h>
#include <unistd.h>
#include <pthread.h>
#include <rexx.h>
static pthread_t target;
static void *halter(void *) {
    usleep(300000);
    printf("halt from another thread=%d\n", (int)RexxSetHalt(getpid(), (thread_id_t)target));
    return NULL;
}
int main(int, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    target = pthread_self();
    pthread_t t;
    pthread_create(&t, NULL, halter, NULL);
    short s = -99; RXSTRING r = {0, NULL};
    int rc = RexxStart(0, NULL, argv[1], NULL, NULL, RXCOMMAND, NULL, &s, &r);
    pthread_join(t, NULL);
    printf("rc=%d result=%s\n", rc, r.strptr ? r.strptr : "(null)");
    return 0;
}
