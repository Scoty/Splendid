/* Test stub: only what splendid_ndlplayer.c uses. */
#include <stddef.h>
typedef void (*NDLMediaCallback)(int type,long long value,const char *str);
typedef void (*NDLReleased)(const char *reason);
enum { NDL_DIRECTMEDIA_APP_STATE_FOREGROUND=1 };
enum { NDL_VIDEO_TYPE_H264=1, NDL_VIDEO_TYPE_H265=2, NDL_AUDIO_TYPE_OPUS=3 };
typedef struct { struct { int width,height,type; } video;
  struct { struct { int type,channels; double sampleRate; void *streamHeader; } opus; } audio; } NDL_DIRECTMEDIA_DATA_INFO_T;
int NDL_DirectMediaInit(const char *app,NDLReleased cb);
int NDL_DirectMediaSetAppState(int s);
int NDL_DirectMediaLoad(NDL_DIRECTMEDIA_DATA_INFO_T *i,NDLMediaCallback cb);
int NDL_DirectAudioPlay(void *b,unsigned int n,long long pts);
int NDL_DirectVideoPlay(void *b,unsigned int n,long long pts);
int NDL_DirectVideoGetRenderBufferLength(int *q);
int NDL_DirectVideoSetFrameDropThreshold(int t);
int NDL_DirectMediaUnload(void);
int NDL_DirectMediaQuit(void);
