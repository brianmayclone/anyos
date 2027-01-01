// SPDX-License-Identifier: MIT
// Exercise the probe's COM calls without creating a device or decoding pixels.
#include "windows_video_output.h"
#include "windows_video_idr.h"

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
static U array_pitch=16;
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
    out->row_pitch=read_case==SHORT_PITCH ? 4*unit-1 : array_pitch;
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

// Exercise non-alternating reconstruction layers, including the last
// representable DPB surface. The source remains a 4x4 coded array.
static int hevc_array_model(void) {
    const Codec *codec=&codecs[unit];
    Desc desc={codec->id,4,4,codec->format};
    static const U layers[][2]={{4,0},{4,3},{4,1},{4,2},{4,0},{16,15},{16,16},{17,0},{0,0}};
    read_case=ARRAY_LAYER;
    for (U i=0;i<sizeof(layers)/sizeof(*layers);i++) {
        U count=layers[i][0];
        source_layer=layers[i][1];
        steps=maps=pauses=flushes=creates=0;
        int ok=check_layer(&read_device,&context,&source,&desc,tight,24*unit,
                           4,4,stage_pause,count,source_layer);
        if (count>16 || source_layer>=count) {
            if (ok || creates || steps || maps || pauses || flushes) return 0;
        } else if (ok!=1 || creates!=1 || steps!=5 || maps!=1 || pauses || flushes!=1) {
            return 0;
        }
    }
    return 1;
}

// A 2x2 crop needs four bytes per visible row, but the coded P010 row
// still requires eight. Even an invalid pitch describes matching visible
// bytes here, so pixel mismatch cannot conceal a missing pitch check.
static int p010_pitch_model(void) {
    Desc desc={codecs[2].id,4,4,104};
    static const U pitches[]={6,8,9,10,14};
    static const unsigned char pixels[]={0,1,64,2,128,3,192,4,0,5,64,6};
    read_case=ARRAY_LAYER;
    source_layer=3;
    for (U i=0;i<sizeof(pitches)/sizeof(*pitches);i++) {
        array_pitch=pitches[i];
        for (U b=0;b<sizeof(padded);b++) padded[b]=0xad;
        for (U row=0;row<3;row++) {
            U offset=(row==2 ? 4 : row)*array_pitch;
            for (U b=0;b<4;b++)
                padded[offset+b]=pixels[row*4+b] | (b%2 ? 0 : 63);
        }
        steps=maps=pauses=flushes=creates=0;
        int ok=check_layer(&read_device,&context,&source,&desc,pixels,sizeof(pixels),
                           2,2,stage_pause,4,source_layer);
        if (ok!=(array_pitch>=8 && !(array_pitch&1)) || creates!=1 || steps!=5 ||
            maps!=1 || pauses || flushes!=1) {
            VALUE("P010 pitch model failed",array_pitch);
            return 0;
        }
    }
    array_pitch=16;
    return 1;
}

static int hevc_payload_model(void) {
    static unsigned char picture[232], stream[128]={0,0,1,38,1};
    unsigned char controls[10]={0,0,0,0,128};
    Payload parts[]={{0,picture,sizeof(picture)},{5,controls,10},{6,stream,sizeof(stream)}};
    if (!valid_picture(parts,3)) return 0;
    // 40 by 24 minimum blocks of eight pixels, Main followed by Main10.
    picture[0]=40; picture[2]=24; picture[4]=1; picture[9]=3;
    if (!hevc_layout(parts,1) || hevc_layout(parts,2)) return 0;
    picture[4]=1|(2<<3)|(2<<6);
    if (!hevc_layout(parts,2) || hevc_layout(parts,1)) return 0;
    picture[0]=16; picture[2]=12;
    if (hevc_layout(parts,2)) return 0;
    picture[0]=40; picture[2]=24; picture[8]=255;
    if (hevc_layout(parts,2)) return 0;
    for (U i=0;i<sizeof(controls);i++) {
        controls[i]^=1;
        if (valid_picture(parts,3)) return 0;
        controls[i]^=1;
    }
    parts[2].size--;
    return !valid_picture(parts,3);
}

// Two 19-picture runs. Picture order restarts at the second IDR, while
// surface assignment and status feedback continue across the boundary.
static int avc_replay_model(void) {
    static unsigned char pictures[38][1040];
    static Payload input[38*AVC_BUFFERS];
    for (U i=0;i<38;i++) {
        unsigned char *p=pictures[i];
        U n=i%19;
        p[0]=7; p[2]=5; // 8 by 6 coded macroblocks
        p[4]=(unsigned char)(i%2);
        p[5]=1;
        p[6]=0x50;
        p[7]=n ? 0x38 : 0xb8;
        p[12]=(unsigned char)(i+1);
        for (U j=16;j<32;j++) p[j]=0xff;
        p[32]=p[36]=(unsigned char)(2*n);
        if (n) {
            p[16]=(unsigned char)((i-1)%2);
            p[40]=p[44]=(unsigned char)(2*(n-1));
            p[176]=(unsigned char)((n-1)%16);
            p[208]=3;
        }
        p[214]=(unsigned char)(n%16);
        p[217]=2;
        input[i*AVC_BUFFERS].type=0;
        input[i*AVC_BUFFERS].size=1040;
        input[i*AVC_BUFFERS].data=p;
    }
    // A standalone IDR uses POC type zero and may have wider number fields.
    unsigned char *single=pictures[0];
    single[217]=0;
    if (!avc_chain(input,1)) return 0;
    single[5]=16;
    single[6]=0xd0;
    single[216]=single[218]=12;
    if (!avc_chain(input,1)) return 0;
    static const unsigned char invalid_idr[][2]={
        {0,6},{1,1},{2,4},{3,1},{4,1},{5,0},{5,17},{6,0xd1},{6,0xe0},{6,0x90},
        {7,0xb0},{7,0xa8},{7,0x38},{8,2},{9,2},{12,0},{15,1},{16,0},
        {32,1},{208,3},{214,1},{216,13},{217,1},{217,2},{218,13}
    };
    for (U i=0;i<sizeof(invalid_idr)/sizeof(*invalid_idr);i++) {
        unsigned char *field=&single[invalid_idr[i][0]];
        unsigned char saved=*field;
        *field=invalid_idr[i][1];
        if (avc_chain(input,1)) {
            VALUE("AVC invalid standalone IDR accepted",i);
            return 0;
        }
        *field=saved;
    }
    single[5]=1;
    single[6]=0x50;
    single[216]=single[218]=0;
    single[217]=2;
    if (!avc_chain(input,19) || !avc_chain(input,38) || avc_chain(input,18) ||
        avc_chain(input,20) || avc_chain(input,37)) return 0;

    // Replay the exact last reference from the first run on the new IDR.
    unsigned char *idr=pictures[19];
    idr[16]=0;
    idr[40]=idr[44]=36;
    idr[176]=2;
    idr[208]=3;
    if (avc_chain(input,38)) return 0;
    idr[16]=0xff;
    idr[40]=idr[44]=idr[176]=idr[208]=0;

    // Individual failures must not hide behind another inconsistent field.
    static const unsigned char bad[][3]={
        {18,0,8},{18,1,1},{18,2,6},{18,3,1},{18,6,0x51},{18,7,0x30},{18,8,2},{18,9,2},
        {37,0,6},{37,2,4},{37,6,0x60},{37,7,0x28},{37,8,1},{37,9,1},
        // FrameNum wraps at picture 16, POC and feedback keep increasing.
        {1,16,1},{18,12,18},{18,4,1},{16,214,16},{16,176,0},{16,32,0},{17,176,16},
        {19,12,1},{37,15,1},{19,4,0},{19,7,0x38},{19,16,0},{19,31,0},
        {19,40,36},{19,176,2},{19,208,3},{20,16,0},{20,44,36},{20,212,1},
        {35,214,16},{35,176,0},{35,32,0},{36,36,2},{37,167,1},{37,207,1}
    };
    for (U i=0;i<sizeof(bad)/sizeof(*bad);i++) {
        unsigned char *field=&pictures[bad[i][0]][bad[i][1]];
        unsigned char saved=*field;
        *field=bad[i][2];
        if ((bad[i][0]<19 && avc_chain(input,19)) || avc_chain(input,38)) {
            VALUE("AVC invalid replay case accepted",i);
            return 0;
        }
        *field=saved;
    }
    return avc_chain(input,19) && avc_chain(input,38);
}

// Feed the layer validator packed picture descriptors only. A compact
// reference-set index of zero can point at any previously written layer.
static int hevc_reference_model(void) {
    static unsigned char pictures[18][232];
    static Payload input[18*HEVC_BUFFERS];
    static const unsigned char layer[13]={0,3,1,2,0,2,3,1,2,3,0,1,3};
    U count=0;
    for (U i=0;i<18;i++) {
        U index=i<13 ? i : i-5; // Replay POCs 8..12 after the continuous clip.
        unsigned char *p=pictures[i];
        p[6]=layer[index];
        p[7]=3;
        p[30]=i==0 ? 7 : i==13 ? 5 : 0;
        p[120]=(unsigned char)index;
        p[228]=(unsigned char)(i+1);
        for (U j=124;j<139;j++) p[j]=0xff;
        for (U j=200;j<224;j++) p[j]=0xff;
        if (i && i!=13) {
            p[124]=layer[index-1];
            p[140]=(unsigned char)(index-1);
            p[200]=0;
        }
        input[HEVC_BUFFERS*i].type=0;
        input[HEVC_BUFFERS*i].size=232;
        input[HEVC_BUFFERS*i].data=p;
    }
    // A standalone IDR only needs surface zero despite the SPS DPB limit.
    if (!hevc_layers(input,1,&count) || count!=1) return 0;
    static const unsigned char invalid_idr[][2]={
        {6,1},{30,5},{120,1},{123,1},{124,1},{200,0},{228,0},{228,2},{231,1}
    };
    for (U i=0;i<sizeof(invalid_idr)/sizeof(*invalid_idr);i++) {
        unsigned char *field=&pictures[0][invalid_idr[i][0]];
        unsigned char saved=*field;
        *field=invalid_idr[i][1];
        if (hevc_layers(input,1,&count)) {
            VALUE("HEVC invalid standalone IDR accepted",i);
            return 0;
        }
        *field=saved;
    }
    if (!hevc_layers(input,13,&count) || count!=4) return 0;
    if (hevc_layers(input,5,&count) || hevc_layers(input,12,&count) ||
        hevc_layers(input,0,&count)) return 0;
    pictures[0][30]=5;
    if (hevc_layers(input,13,&count) || hevc_layers(input,4,&count) ||
        hevc_layers(input,6,&count)) return 0;
    pictures[0][30]=7;

    if (!hevc_layers(input,18,&count) || count!=4) return 0;
    unsigned char *cra=pictures[13];
    // Layer 3 really holds POC 12 immediately before the seek. Even an
    // inactive entry for this exact picture must fail at the CRA boundary.
    cra[124]=layer[12];
    cra[140]=12;
    if (hevc_layers(input,18,&count)) return 0;
    cra[200]=0;
    if (hevc_layers(input,18,&count)) return 0;
    cra[124]=cra[200]=0xff;
    cra[140]=0;

    // Change the whole suffix so the only count mismatch is at the seek.
    for (U i=13;i<18;i++) pictures[i][7]=4;
    if (hevc_layers(input,18,&count)) return 0;
    for (U i=13;i<18;i++) pictures[i][7]=3;
    cra[30]=7;
    if (hevc_layers(input,18,&count)) return 0;
    cra[30]=5;
    pictures[17][231]=1;
    if (hevc_layers(input,18,&count)) return 0;
    pictures[17][231]=0;
    const Payload *seek=input+13*HEVC_BUFFERS;
    // A standalone seek must reject the replay's continued feedback 14..18.
    if (hevc_layers(seek,5,&count)) return 0;
    for (U i=13;i<18;i++) pictures[i][228]=(unsigned char)(i-12);
    if (hevc_layers(input,18,&count)) return 0;

    // Feedback 1..5 is valid only for a standalone CRA run.
    if (!hevc_layers(seek,5,&count) || count!=4) return 0;
    pictures[15][228]=2;
    if (hevc_layers(seek,5,&count)) return 0;
    pictures[15][228]=3;
    pictures[17][231]=1;
    if (hevc_layers(seek,5,&count)) return 0;
    pictures[17][231]=0;
    cra[124]=layer[7];
    cra[140]=7;
    if (hevc_layers(seek,5,&count)) return 0;
    cra[124]=0xff;
    cra[140]=0;
    cra[208]=0;
    if (hevc_layers(seek,5,&count)) return 0;
    cra[208]=0xff;
    cra[30]=7;
    if (hevc_layers(seek,5,&count)) return 0;
    cra[30]=0;
    if (hevc_layers(seek,5,&count)) return 0;

    // Keep POC 0 inactive in the second picture, then use it from index 1.
    pictures[1][200]=0xff;
    pictures[2][125]=0;
    pictures[2][201]=1;
    if (!hevc_layers(input,13,&count) || count!=4) return 0;
    pictures[1][200]=0;
    pictures[2][125]=pictures[2][201]=0xff;
    // Change one field at a time: unknown layer, stale POC after reuse,
    // inconsistent array extent, bad reconstruction or reference-set index.
    static const unsigned char bad[][3]={
        {0,228,0},{6,228,6},{12,228,14},{12,231,1},
        {1,124,2},{5,140,0},{5,143,1},{12,7,2},{12,6,4},{12,124,4},
        {2,200,3},{2,208,1},{2,208,0},{2,216,0},{1,125,0},{1,6,0}
    };
    for (U i=0;i<sizeof(bad)/sizeof(*bad);i++) {
        unsigned char *value=&pictures[bad[i][0]][bad[i][1]];
        unsigned char saved=*value;
        *value=bad[i][2];
        if (hevc_layers(input,13,&count)) {
            VALUE("HEVC invalid layer case accepted",i);
            return 0;
        }
        *value=saved;
    }
    input[36].size=231;
    if (hevc_layers(input,13,&count)) return 0;
    input[36].size=232;
    input[36].type=5;
    return !hevc_layers(input,13,&count);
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
        if (!hevc_array_model() || !cropped_model(&desc)) return 0;
        if (unit==2 && !p010_pitch_model()) return 0;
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
    if (!hevc_payload_model() || !hevc_reference_model()) {
        LOG("HEVC reference model failed");
        ExitProcess(1);
        return;
    }
    LOG("HEVC array and P010 pitch model PASS decoded=0");
    if (!avc_replay_model()) {
        LOG("AVC replay model failed");
        ExitProcess(1);
        return;
    }
    LOG("AVC replay model PASS decoded=0");
    if (!submit_model()) {
        LOG("submission model failed");
        ExitProcess(1);
        return;
    }
    LOG("submission model PASS decoded=0");
    LOG("submission diagnostics PASS combined=preserved decoded=0");
    if (!adapter_model()) {
        LOG("adapter model failed");
        ExitProcess(1);
        return;
    }
    LOG("adapter model PASS decoded=0");
    ExitProcess(0);
}
