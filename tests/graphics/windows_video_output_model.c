// SPDX-License-Identifier: MIT
// Exercise the probe's COM calls without creating a device or decoding pixels.
#include "windows_video_output.h"

enum Scenario {
    READY, TEXTURE_FAILED, TEXTURE_NULL, VIEW_FAILED, VIEW_NULL
};

static enum Scenario scenario;
static const Codec *expected;
static U trace, invalid;
static Obj mock_device, mock_video, mock_texture, mock_view, mock_decoder;

// Trace digits distinguish call order, premature releases and double releases.
static U drop_object(Obj *self) {
    if (self == &mock_view) trace=trace*10+3;
    else if (self == &mock_texture) trace=trace*10+4;
    else if (self == &mock_decoder) trace=trace*10+5;
    else invalid=1;
    return 0;
}

static int make_texture(Obj *self,const Texture *t,const void *initial,Obj **out) {
    trace=trace*10+1;
    if (self!=&mock_device || !t || !out || initial ||
        t->width!=1920 || t->height!=1080 || t->mips!=1 || t->layers!=1 ||
        t->format!=expected->format || t->samples!=1 || t->quality ||
        t->usage || t->bind!=0x200 || t->cpu || t->misc) {
        invalid=1;
        return -1;
    }
    *out=0;
    if (scenario==TEXTURE_FAILED) return -1;
    if (scenario!=TEXTURE_NULL) *out=&mock_texture;
    return 0;
}

static int make_view(Obj *self,Obj *resource,const Output *o,Obj **out) {
    trace=trace*10+2;
    if (self!=&mock_video || resource!=&mock_texture || !o || !out ||
        !equal(&o->profile,&expected->id) || o->dimension!=1 || o->layer) {
        invalid=1;
        return -1;
    }
    *out=0;
    if (scenario==VIEW_FAILED) return -1;
    if (scenario!=VIEW_NULL) *out=&mock_view;
    return 0;
}

static U attempts,queries,fail_short;
static Config config;

static int get_config(Obj *self,const Desc *desc,U index,Config *out) {
    queries++;
    if (self!=&mock_video || !equal(&desc->profile,&expected->id) || index>5) {
        invalid=1;
        return -1;
    }
    if (index==0) return -1;
    // Protected, zero, unknown, long, short. Never pass the first three to Create.
    config.bitstream_encryption=no_encrypt;
    if (index==1) config.bitstream_encryption.a++;
    static const U modes[]={0,1,0,3,1,2};
    config.raw=modes[index];
    config.minimum=3;
    // Freestanding test, no CRT memcpy.
    for (U j=0;j<sizeof(config);j++) ((unsigned char *)out)[j]=((unsigned char *)&config)[j];
    return 0;
}

static int make_decoder(Obj *self,const Desc *desc,const Config *c,Obj **out) {
    if (self!=&mock_video || !equal(&desc->profile,&expected->id) ||
        !equal(&c->bitstream_encryption,&no_encrypt) || c->minimum!=3) invalid=1;
    attempts=attempts*10+c->raw;
    if (fail_short && c->raw==2) return -1;
    *out=&mock_decoder;
    return 0;
}

static int configs(const Desc *desc,U avc) {
    scenario=READY;
    queries=attempts=trace=invalid=0;
    if (try_configs(&mock_device,&mock_video,expected,desc,257) || queries) return 0;
    if (try_configs(&mock_device,&mock_video,expected,desc,4) || attempts || trace) return 0;
    for (fail_short=0;fail_short<2;fail_short++) {
        attempts=trace=0;
        if (!try_configs(&mock_device,&mock_video,expected,desc,6) || invalid ||
            attempts!=(avc ? (fail_short ? 21u : 2u) : 1u) || trace!=12345) return 0;
    }
    return 1;
}

void mainCRTStartup(void) {
    static void *device_methods[6]={[2]=drop_object,[5]=make_texture};
    static void *video_methods[16]={[2]=drop_object,[3]=make_decoder,[7]=make_view,[15]=get_config};
    static void *resource_methods[3]={[2]=drop_object};
    static const U traces[]={1234,1,1,124,124};
    mock_device.vt=device_methods;
    mock_video.vt=video_methods;
    mock_texture.vt=resource_methods;
    mock_view.vt=resource_methods;
    mock_decoder.vt=resource_methods;
    for (U i=0;i<sizeof(codecs)/sizeof(*codecs);i++) {
        expected=&codecs[i];
        Desc desc={expected->id,1920,1080,expected->format};
        if (!configs(&desc,i==0)) {
            VALUE("configuration selection failed",i);
            ExitProcess(1);
            return;
        }
        for (U j=0;j<sizeof(traces)/sizeof(*traces);j++) {
            scenario=(enum Scenario)j;
            trace=invalid=0;
            int ok=output_view(&mock_device,&mock_video,&desc);
            if (invalid || ok!=(scenario==READY) || trace!=traces[j]) {
                VALUE("output model failed codec",i);
                VALUE("scenario",j);
                VALUE("trace",trace);
                ExitProcess(1);
                return;
            }
        }
    }
    LOG("clear configuration model PASS decoded=0");
    LOG("output model PASS decoded=0");
    ExitProcess(0);
}
