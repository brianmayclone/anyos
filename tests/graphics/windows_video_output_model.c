// SPDX-License-Identifier: MIT
// Exercise the probe's COM calls without creating a device or decoding pixels.
#include "windows_video_output.h"
#include "windows_video_readback.h"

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

// Four luma rows and two interleaved chroma rows. Padding is not visible.
enum ReadCase { MATCH, BAD_Y, BAD_U, BAD_V, BUSY, SHORT_PITCH, NULL_DATA,
                CROP, CROP_BAD, TRANSIENT, PERMANENT, MAP_ERROR, ARRAY_LAYER };
static Obj read_device,context,source,staging;
static U read_case,steps,unit,maps,pauses,flushes,source_layer,creates;
static unsigned char padded[6*16],tight[6*8];

static int stage_create(Obj *self,const Texture *t,const void *data,Obj **out) {
    creates++;
    if (self!=&read_device || steps || data || !t || !out ||
        t->width!=4 || t->height!=4 || t->mips!=1 || t->layers!=1 ||
        t->format!=(unit==1 ? 103u : 104u) || t->samples!=1 || t->quality || t->bind ||
        t->usage!=3 || t->cpu!=0x20000 || t->misc) return -1;
    steps=1;
    *out=&staging;
    return 0;
}

static void stage_copy(Obj *self,Obj *dst,Obj *src) {
    steps=(read_case!=ARRAY_LAYER && steps==1 && self==&context &&
           dst==&staging && src==&source) ? 2 : 99;
}

static void stage_region(Obj *self,Obj *dst,U sub,U x,U y,U z,Obj *src,U layer,const void *box) {
    // One mip per array slice, one non-array staging destination.
    steps=(read_case==ARRAY_LAYER && steps==1 && self==&context && dst==&staging &&
           !sub && !x && !y && !z && src==&source && layer==source_layer && !box) ? 2 : 99;
}

static void stage_flush(Obj *self) {
    if (self!=&context || steps!=2 || maps || flushes) steps=99;
    flushes++;
}

static void stage_pause(U milliseconds) {
    if (steps!=3 || milliseconds!=1 || maps!=pauses+1 || pauses>=200) steps=99;
    else steps=2;
    pauses++;
}

static int stage_map(Obj *self,Obj *resource,U sub,U mode,U flags,Mapped *out) {
    if (steps!=2 || self!=&context || resource!=&staging || sub || mode!=1 ||
        flags!=0x100000 || !out || flushes!=(U)(read_case>=CROP) || maps!=pauses) {
        steps=99;
        return -1;
    }
    steps=3;
    maps++;
    if (read_case==BUSY || read_case==PERMANENT || (read_case==TRANSIENT && maps<201))
        return (int)0x887a000a;
    if (read_case==MAP_ERROR) return (int)0x887a0005;
    out->data=read_case==NULL_DATA ? 0 : padded;
    out->row_pitch=read_case==SHORT_PITCH ? 4*unit-1 : 16;
    out->depth_pitch=sizeof(padded);
    return 0;
}

static void stage_unmap(Obj *self,Obj *resource,U sub) {
    steps=(steps==3 && self==&context && resource==&staging && !sub) ? 4 : 99;
}

static U stage_drop(Obj *self) {
    int failed=read_case==BUSY || read_case==PERMANENT || read_case==MAP_ERROR;
    steps=(self==&staging && steps==(failed ? 3u : 4u)) ? 5 : 99;
    return 0;
}

static int cropped_model(const Desc *desc) {
    // Top-left 2x2 luma followed by one UV pair from coded row four.
    static const U indices[]={0,1,4,5,16,17};
    unsigned char visible[12];
    for (U i=0;i<6;i++) for (U b=0;b<unit;b++)
        visible[i*unit+b]=tight[indices[i]*unit+b];
    // Disturb cropped luma, chroma and row padding independently.
    padded[2*unit]^=0xff;
    padded[2*16]^=0xff;
    padded[4*16+2*unit]^=0xff;
    padded[15]^=0xff;
    steps=maps=pauses=flushes=0;
    if (check_cropped(&read_device,&context,&source,desc,visible,6*unit-1,2,2,stage_pause)
        || steps || maps || pauses || flushes) return 0;
    for (read_case=CROP;read_case<=MAP_ERROR;read_case++) {
        steps=maps=pauses=flushes=0;
        if (read_case==CROP_BAD) visible[5*unit]^=0x40;
        int ok=check_cropped(&read_device,&context,&source,desc,visible,6*unit,2,2,stage_pause);
        if (read_case==CROP_BAD) visible[5*unit]^=0x40;
        U retries=(read_case==TRANSIENT || read_case==PERMANENT) ? 200 : 0;
        if (steps!=5 || flushes!=1 || pauses!=retries || maps!=retries+1 ||
            ok!=(read_case==CROP || read_case==TRANSIENT)) {
            VALUE("cropped model failed case",read_case);
            return 0;
        }
    }
    return 1;
}

static int array_model(const Desc *desc) {
    read_case=ARRAY_LAYER;
    for (source_layer=0;source_layer<=2;source_layer++) {
        steps=maps=pauses=flushes=creates=0;
        int ok=check_layer(&read_device,&context,&source,desc,tight,24*unit,
                           4,4,stage_pause,2,source_layer);
        if (source_layer==2) {
            if (ok || creates || steps || maps || pauses || flushes) return 0;
        } else if (ok!=1 || creates!=1 || steps!=5 || maps!=1 || pauses || flushes!=1) {
            return 0;
        }
    }
    return 1;
}

static int readback_model(void) {
    static void *dev[6]={[5]=stage_create};
    static void *ctx[112]={[14]=stage_map,[15]=stage_unmap,[46]=stage_region,
                           [47]=stage_copy,[111]=stage_flush};
    static void *resource[3]={[2]=stage_drop};
    read_device.vt=dev;
    context.vt=ctx;
    staging.vt=source.vt=resource;
    for (unit=1;unit<=2;unit++) {
        const Codec *codec=&codecs[unit==1 ? 0 : 2];
        Desc desc={codec->id,4,4,codec->format};
        for (read_case=MATCH;read_case<=NULL_DATA;read_case++) {
            for (U i=0;i<24;i++) {
                U at=(i/4)*16+(i%4)*unit;
                U value=unit==2 ? (31*i+277)*64 : 7*i+11;
                tight[i*unit]=(unsigned char)value;
                padded[at]=(unsigned char)(value | (unit==2 ? 63 : 0));
                if (unit==2) tight[i*unit+1]=padded[at+1]=(unsigned char)(value>>8);
            }
            // Flip the least significant meaningful bit in the last Y, U or V.
            if (read_case>=BAD_Y && read_case<=BAD_V) {
                U row=read_case==BAD_Y ? 3 : 5;
                U col=read_case==BAD_U ? 2 : 3;
                padded[row*16+col*unit]^=unit==2 ? 64 : 1;
            }
            steps=maps=pauses=flushes=0;
            int ok=check_readback(&read_device,&context,&source,&desc,tight,24*unit);
            if (steps!=5 || maps!=1 || pauses || flushes || ok!=(read_case==MATCH)) {
                VALUE("readback model format",desc.format);
                VALUE("readback model case",read_case);
                VALUE("readback model step",steps);
                return 0;
            }
        }
        if (!array_model(&desc)) {
            VALUE("array model failed layer",source_layer);
            return 0;
        }
        if (!cropped_model(&desc)) return 0;
    }
    return 1;
}

#include "windows_video_submit_model.h"
#include "windows_video_adapter_model.h"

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
    if (!readback_model()) {
        ExitProcess(1);
        return;
    }
    LOG("readback model PASS decoded=0");
    LOG("array model PASS decoded=0");
    if (!submit_model()) {
        LOG("submission model failed");
        ExitProcess(1);
        return;
    }
    LOG("submission model PASS decoded=0");
    if (!adapter_model()) {
        LOG("adapter model failed");
        ExitProcess(1);
        return;
    }
    LOG("adapter model PASS decoded=0");
    ExitProcess(0);
}
