// AAC for Android's list of codecs, decoded by FFmpeg (LGPL 2.1).
//
// Android's own component of this name needs a library whose license is not free enough for anyOS.
// This one answers the same questions, with the exception of the settings for the dynamic range:
// FFmpeg always plays the full range.
#pragma once

#include <SimpleC2Component.h>

#include <vector>

struct AVCodecContext;
struct AVFrame;
struct AVPacket;

namespace android {

struct AacDecoder : public SimpleC2Component {
    class Settings;

    AacDecoder(const char *name, c2_node_id_t id, const std::shared_ptr<Settings> &settings);
    ~AacDecoder() override;

    c2_status_t onInit() override;
    c2_status_t onStop() override;
    void onReset() override;
    void onRelease() override;
    c2_status_t onFlush_sm() override;
    void process(const std::unique_ptr<C2Work> &work, const std::shared_ptr<C2BlockPool> &pool) override;
    c2_status_t drain(uint32_t mode, const std::shared_ptr<C2BlockPool> &pool) override;

private:
    bool open();
    void close();
    // Decodes one buffer of the app into mSamples
    bool decode(const uint8_t *data, size_t size);
    void append(const AVFrame *frame);
    bool announce(const std::unique_ptr<C2Work> &work);

    std::shared_ptr<Settings> mSettings;
    std::vector<uint8_t> mConfig;  // How the sound is coded, from the first buffer
    AVCodecContext *mDecoder = nullptr;
    AVPacket *mPacket = nullptr;
    AVFrame *mFrame = nullptr;
    std::vector<int16_t> mSamples;
    int mRate = 0, mChannels = 0;
    uint32_t mSpeakers = 0;
    int mToldRate = 0, mToldChannels = 0;
    size_t mLastSize = 0;  // Samples of the last good buffer, the length of the silence for a broken one

    C2_DO_NOT_COPY(AacDecoder);
};

}  // namespace android
