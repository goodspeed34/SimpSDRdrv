// Linux test double. The removed USB interface disappears from discovery,
// but the current audio read never returns, even after a fresh device arrives.
#include <portaudio.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <wchar.h>

struct device {
    const char *path;
    uint16_t vid,pid;
    const wchar_t *serial;
    uint16_t release;
    const wchar_t *maker,*product;
    uint16_t page,usage;
    int interface;
    struct device *next;
};
static struct device fake = {.path="test",.product=L"SimpSDR v7"};
static char reply[64];
static unsigned lo;
static int present(void) { return access(getenv("V7_TEST_PRESENT"), F_OK)==0; }

struct device *hid_enumerate(uint16_t vid,uint16_t pid) {
    return vid==0xcafe && pid==0x4015 && present() ? &fake : NULL;
}
void hid_free_enumeration(void *d) {}
void *hid_open_path(const char *path) { return &fake; }
void hid_close(void *h) {}
int hid_write(void *h,const unsigned char *data,size_t size) {
    const char *cmd=(const char *)data+1;
    if (!present()) return -1;
    if (!strncmp(cmd,"att ",4))
        snprintf(reply,sizeof(reply),"OK BPF=40m ATT=0");
    else {
        if (!strncmp(cmd,"lo ",3)) lo=atoi(cmd+3);
        snprintf(reply,sizeof(reply),"OK LO=%u MS=0x41 RATE=96000",lo);
    }
    return (int)size;
}
int hid_read_timeout(void *h,unsigned char *data,size_t n,int ms) {
    memcpy(data,reply,strlen(reply));
    return (int)strlen(reply);
}
PaError Pa_Initialize(void) { return 0; }
PaError Pa_Terminate(void) { return 0; }
PaDeviceIndex Pa_GetDeviceCount(void) { return 1; }
const PaDeviceInfo *Pa_GetDeviceInfo(PaDeviceIndex i) {
    static PaDeviceInfo info={.name="SimpSDR v7",.maxInputChannels=2};
    return &info;
}
PaError Pa_OpenStream(PaStream **p,const PaStreamParameters *in,
                      const PaStreamParameters *out,double rate,unsigned long frames,
                      PaStreamFlags flags,PaStreamCallback *callback,void *data) {
    *p=&fake;
    return 0;
}
PaError Pa_StartStream(PaStream *p) { return 0; }
PaError Pa_CloseStream(PaStream *p) { return 0; }
PaError Pa_ReadStream(PaStream *p,void *buffer,unsigned long frames) {
    usleep(10000);
    if (!present()) {
        FILE *marker=fopen(getenv("V7_TEST_BLOCKED"),"w");
        if (marker) { fprintf(marker,"%d",getpid()); fclose(marker); }
        for (;;) pause();
    }
    memset(buffer,0,frames*2*sizeof(float));
    return 0;
}
