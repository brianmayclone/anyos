/* Defensive certificate validation through the established BearSSL verifier. */
#include "bearssl.h"
#include <string.h>
typedef struct { unsigned char data[4096]; size_t len; int overflow; } dn_buf;
static void dn_append(void *opaque,const void *data,size_t len) {
 dn_buf *b=opaque;if(len>sizeof(b->data)-b->len){b->overflow=1;return;}
 memcpy(b->data+b->len,data,len);b->len+=len;
}
/* chain is a sequence of little-endian u32 length + DER, leaf first. */
unsigned anysonar_verify_chain(const unsigned char *chain,size_t chain_len,
 const unsigned char *root,size_t root_len,const char *host,unsigned days,unsigned seconds) {
 br_x509_decoder_context decoder;dn_buf dn;memset(&dn,0,sizeof(dn));
 br_x509_decoder_init(&decoder,dn_append,&dn);br_x509_decoder_push(&decoder,root,root_len);
 br_x509_pkey *key=br_x509_decoder_get_pkey(&decoder);
 if(!key||dn.overflow||!dn.len)return 0xffff;
 br_x509_trust_anchor anchor;memset(&anchor,0,sizeof(anchor));anchor.dn.data=dn.data;anchor.dn.len=dn.len;
 anchor.flags=BR_X509_TA_CA;anchor.pkey=*key;
 br_x509_minimal_context verifier;br_x509_minimal_init_full(&verifier,&anchor,1);
 br_x509_minimal_set_time(&verifier,days,seconds);
 const br_x509_class **v=&verifier.vtable;(*v)->start_chain(v,host);
 size_t pos=0;unsigned count=0;
 while(pos<chain_len){if(chain_len-pos<4)return 0xffff;
 size_t n=(size_t)chain[pos]|(size_t)chain[pos+1]<<8|(size_t)chain[pos+2]<<16|(size_t)chain[pos+3]<<24;pos+=4;
 if(!n||n>chain_len-pos||++count>16)return 0xffff;
 (*v)->start_cert(v,(uint32_t)n);(*v)->append(v,chain+pos,n);(*v)->end_cert(v);pos+=n;
 }
 if(!count)return 0xffff;return (*v)->end_chain(v);
}
