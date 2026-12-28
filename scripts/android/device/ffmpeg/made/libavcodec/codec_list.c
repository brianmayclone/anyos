static const FFCodec * const codec_list[] = {
#ifdef AXE_ENCODER
    &ff_aac_encoder,
#endif
#ifdef AXE_DECODER
    &ff_aac_decoder,
#endif
    NULL };
