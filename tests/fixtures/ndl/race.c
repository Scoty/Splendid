/* Races NDL callbacks against splendid_hw_open/close, the way LG's decoder
 * threads can still be inside a callback while the session closes. Built with
 * AddressSanitizer by tests/ndl-race.test.sh; the NDL calls are stubs. */
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include "NDL_directmedia.h"

void *splendid_hw_open(const char *, int, int, const char *);
void splendid_hw_close(void *);
int splendid_hw_feed(void *, const void *, size_t, int64_t);
int64_t splendid_hw_frames_rendered(void *);

static NDLMediaCallback saved = NULL;
static NDLReleased released = NULL;
static int stop = 0;

/* Keeps the callback pointers it was given and fires them all the time. */
static void *fire(void *unused) {
    (void)unused;
    while (!__atomic_load_n(&stop, __ATOMIC_ACQUIRE)) {
        NDLMediaCallback cb = __atomic_load_n(&saved, __ATOMIC_ACQUIRE);
        if (cb) {
            cb(0, 1, NULL);
            cb(0x1a, 0, NULL);
            cb(0x55, 0, NULL);
        }
        NDLReleased r = __atomic_load_n(&released, __ATOMIC_ACQUIRE);
        if (r) r("test");
    }
    return NULL;
}

int NDL_DirectMediaInit(const char *app, NDLReleased cb) { (void)app; __atomic_store_n(&released, cb, __ATOMIC_RELEASE); return 0; }
int NDL_DirectMediaSetAppState(int state) { (void)state; return 0; }
int NDL_DirectMediaLoad(NDL_DIRECTMEDIA_DATA_INFO_T *info, NDLMediaCallback cb) { (void)info; __atomic_store_n(&saved, cb, __ATOMIC_RELEASE); return 0; }
int NDL_DirectAudioPlay(void *b, unsigned int n, long long pts) { (void)b; (void)n; (void)pts; return 0; }
int NDL_DirectVideoPlay(void *b, unsigned int n, long long pts) { (void)b; (void)n; (void)pts; return 0; }
int NDL_DirectVideoGetRenderBufferLength(int *queued) { *queued = 1; return 0; }
int NDL_DirectVideoSetFrameDropThreshold(int t) { (void)t; return 0; }
int NDL_DirectMediaUnload(void) { return 0; }
int NDL_DirectMediaQuit(void) { return 0; }

int main(void) {
    pthread_t thread;
    char frame[16] = {0};
    pthread_create(&thread, NULL, fire, NULL);
    for (int i = 0; i < 20000; i++) {
        void *p = splendid_hw_open("test", 1920, 1080, "H264");
        if (!p) { fprintf(stderr, "open refused after %d sessions\n", i); return 1; }
        if (splendid_hw_open("test", 1920, 1080, "H264")) { fprintf(stderr, "a second session opened\n"); return 1; }
        splendid_hw_feed(p, frame, sizeof frame, 0);
        splendid_hw_frames_rendered(p);
        splendid_hw_close(p);
        if (splendid_hw_feed(p, frame, sizeof frame, 0) != -1) { fprintf(stderr, "fed a closed session\n"); return 1; }
    }
    __atomic_store_n(&stop, 1, __ATOMIC_RELEASE);
    pthread_join(thread, NULL);
    return 0;
}
