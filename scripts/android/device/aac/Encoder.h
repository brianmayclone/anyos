// AAC for apps that record sound, made by FFmpeg (LGPL 2.1).
//
// Only the ordinary kind (AAC-LC): an app that asks for a kind for very low bit rates gets this one too,
// and the description that goes into its file says so.
#pragma once

#include <SimpleC2Component.h>

#include <deque>
#include <vector>

struct AVCodecContext;
struct AVFrame;
struct AVPacket;

namespace android {

struct AacEncoder : public SimpleC2Component {
    class Settings;

    AacEncoder(const char *name, c2_node_id_t id, const std::shared_ptr<Settings> &settings);
    ~AacEncoder() override;

    c2_status_t onInit() override;
    c2_status_t onStop() override;
    void onReset() override;
    void onRelease() override;
    c2_status_t onFlush_sm() override;
    void process(const std::unique_ptr<C2Work> &work, const std::shared_ptr<C2BlockPool> &pool) override;
    c2_status_t drain(uint32_t mode, const std::shared_ptr<C2BlockPool> &pool) override;

private:
    struct Piece {
        std::shared_ptr<C2Buffer> buffer;
        int64_t time;
    };

    bool open();
    void restart();
    int64_t duration(size_t bytes) const;
    // Gives COUNT samples per channel to FFmpeg, nothing for the end, and collects what it has ready
    c2_status_t encode(const uint8_t *data, int count, const std::shared_ptr<C2BlockPool> &pool, std::vector<Piece> *pieces);

    std::shared_ptr<Settings> mSettings;
    AVCodecContext *mEncoder = nullptr;
    AVPacket *mPacket = nullptr;
    AVFrame *mFrame = nullptr;
    int mRate = 0, mChannels = 0;
    bool mDescribed = false;       // The app has the description of the sound
    std::vector<uint8_t> mInput;   // Sound that does not fill a frame yet
    int64_t mTime = 0;             // When mInput begins, in microseconds
    int64_t mEnd = INT64_MIN;      // When the sound so far ends
    std::deque<int64_t> mTimes;    // Of the frames that FFmpeg still holds
    int64_t mNext = 0;             // Time for a packet that belongs to no frame
    uint64_t mIndex = 0;
    std::vector<float> mSamples;

    C2_DO_NOT_COPY(AacEncoder);
};

}  // namespace android
