// SPDX-License-Identifier: MIT
// Win64 Uniscribe via the public exports, using the DirectWrite bitmap DC.
static int test_uniscribe(uintptr_t dc) {
    uintptr_t dll = LoadLibraryA("usp10.dll");
    unsigned (*layout)(int,const unsigned char *,int *,int *) = GetProcAddress(dll,"ScriptLayout");
    unsigned (*itemize)(const void *,int,int,const void *,const void *,void *,unsigned *,int *) =
        GetProcAddress(dll,"ScriptItemizeOpenType");
    unsigned (*breaks)(const void *,int,const void *,void *) = GetProcAddress(dll,"ScriptBreak");
    unsigned (*cmap)(uintptr_t,void **,const void *,int,unsigned,uint16_t *) =
        GetProcAddress(dll,"ScriptGetCMap");
    unsigned (*release)(void **) = GetProcAddress(dll,"ScriptFreeCache");
    unsigned (*properties)(uintptr_t,void **,void *) = GetProcAddress(dll,"ScriptGetFontProperties");
    unsigned (*scripts)(const void ***,int *) = GetProcAddress(dll,"ScriptGetProperties");
    if (!dll || !layout || !itemize || !breaks || !cmap || !release || !properties || !scripts) return 0;
    const unsigned char levels[] = {0,1,1,2,2,0};
    int visual[6], logical[6];
    if (layout(6,levels,visual,logical) || visual[1] != 3 || visual[2] != 4 ||
        visual[3] != 2 || visual[4] != 1 || layout(6,levels,NULL,logical)) return 0;
    for (int i = 0; i < 6; ++i) if (logical[visual[i]] != i) return 0;
    struct { int pos; uint16_t flags, state; } items[3];
    unsigned tags[3];
    int count, n;
    const void **list;
    unsigned char attr[4];
    const unsigned merged = 0x01000009; // fMergeNeutralItems, as Word asks for a centered line
    if (scripts(&list,&n) || !list || n < 3 ||
        itemize(L"A B\u03a9",4,2,NULL,NULL,items,tags,&count) != 0x8007000e ||
        itemize(L"A B\u03a9",4,3,&merged,NULL,items,tags,&count) || count != 2 ||
        itemize(L"A B\u03a9",4,3,NULL,NULL,items,tags,&count) || count != 2 ||
        items[0].pos || items[1].pos != 3 || items[2].pos != 4 ||
        tags[0] != 0x6e74616c || tags[1] != 0x6b657267 ||
        breaks(L"A B\u0300",4,&items[0].flags,attr) || !(attr[1] & 2) ||
        !(attr[2] & 1) || (attr[3] & 4)) return 0;
    void *cache = NULL;
    unsigned (*font_scripts)(uintptr_t,void **,void *,int,unsigned *,int *) =
        GetProcAddress(dll,"ScriptGetFontScriptTags");
    unsigned (*languages)(uintptr_t,void **,void *,unsigned,int,unsigned *,int *) =
        GetProcAddress(dll,"ScriptGetFontLanguageTags");
    unsigned (*features)(uintptr_t,void **,void *,unsigned,unsigned,int,unsigned *,int *) =
        GetProcAddress(dll,"ScriptGetFontFeatureTags");
    unsigned ot[80];
    void *font_cache = NULL;
    if (!font_scripts || !languages || !features ||
        font_scripts(dc,&font_cache,NULL,0,NULL,&count) != 0x8007000e || count < 2 ||
        font_scripts(0,&font_cache,&items[0].flags,80,ot,&count) || count != 1 || ot[0] != tags[0] ||
        languages(0,&font_cache,NULL,tags[0],80,ot,&count) || !count ||
        features(0,&font_cache,NULL,tags[0],0,80,ot,&count) || !count ||
        release(&font_cache)) return 0;
    int kern = 0;
    for (int i = 0; i < count; ++i) if (ot[i] == 0x6e72656b) kern = 1;
    if (!kern) return 0;
    unsigned (*shape)(uintptr_t,void **,void *,unsigned,unsigned,int *,void *,int,
        const uint16_t *,int,int,uint16_t *,uint16_t *,uint16_t *,unsigned *,int *) =
        GetProcAddress(dll,"ScriptShapeOpenType");
    unsigned (*place)(uintptr_t,void **,void *,unsigned,unsigned,int *,void *,int,
        const uint16_t *,uint16_t *,uint16_t *,int,uint16_t *,unsigned *,int,int *,void *,int *) =
        GetProcAddress(dll,"ScriptPlaceOpenType");
    uint16_t clusters[9], props[9], shaped[9], expected[5];
    const uint16_t sample[] = {0xe4,0xf6,0xfc,0xdf,0x20ac,'A',0x301,0xd83d,0xde00};
    unsigned attributes[9];
    int advance[9], offsets[18], abc[3], length = 9;
    if (!shape || !place ||
        shape(dc,&cache,&items[0].flags,tags[0],0,&length,NULL,1,sample,9,2,clusters,props,
              shaped,attributes,&count) != 0x8007000e ||
        shape(dc,&cache,&items[0].flags,tags[0],0,&length,NULL,1,sample,9,9,clusters,props,
              shaped,attributes,&count) || count != 8 || clusters[5] != clusters[6] ||
        clusters[7] != clusters[8] || cmap(dc,&cache,sample,5,0,expected) ||
        place(dc,&cache,&items[0].flags,tags[0],0,&length,NULL,1,sample,clusters,props,9,
              shaped,attributes,count,advance,offsets,abc) || advance[6]) return 0;
    int total = 0;
    for (int i = 0; i < count; ++i) {
        if (i < 5 && (shaped[i] != expected[i] || advance[i] <= 0)) return 0;
        total += advance[i];
    }
    if (total != abc[0] + abc[1] + abc[2] || release(&cache)) return 0;
    uint16_t ids[3], again;
    struct { int bytes; uint16_t blank, missing, invalid, kashida; int width; } font = {16};
    return cmap(0,&cache,L"A",1,0,ids) == 0x8000000a && !cache &&
        !cmap(dc,&cache,L"A B",3,0,ids) && cache && ids[0] && ids[2] && ids[0] != ids[2] &&
        !cmap(0,&cache,L"A",1,0,&again) && again == ids[0] &&
        !properties(0,&cache,&font) && font.blank == ids[1] &&
        !release(&cache) && !cache;
}
