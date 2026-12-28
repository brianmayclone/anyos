#define LOG_TAG "AacEncoder"
#include "Encoder.h"

#include <C2PlatformSupport.h>
#include <SimpleC2Interface.h>
#include <log/log.h>
#include <media/stagefright/foundation/MediaDefs.h>

#include <algorithm>
#include <cstring>

extern "C" {
#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
}

namespace android {

namespace {
constexpr char NAME[] = "c2.android.aac.encoder";
constexpr int MOST_CHANNELS = 6;
constexpr int FRAME = 1024;  // Samples per channel in one packet

// Android and FFmpeg give the channels in the same order.
AVChannelLayout layout(int channels) {
    switch (channels) {
        case 1: return AV_CHANNEL_LAYOUT_MONO;
        case 2: return AV_CHANNEL_LAYOUT_STEREO;
        case 3: return AV_CHANNEL_LAYOUT_SURROUND;
        case 4: return AV_CHANNEL_LAYOUT_4POINT0;
        case 5: return AV_CHANNEL_LAYOUT_5POINT0_BACK;
        default: return AV_CHANNEL_LAYOUT_5POINT1_BACK;
    }
}
}  // namespace

class AacEncoder::Settings : public SimpleInterface<void>::BaseParams {
public:
    explicit Settings(const std::shared_ptr<C2ReflectorHelper> &helper)
        : SimpleInterface<void>::BaseParams(helper, NAME, C2Component::KIND_ENCODER, C2Component::DOMAIN_AUDIO,
                                            MEDIA_MIMETYPE_AUDIO_AAC) {
        noPrivateBuffers();
        noInputReferences();
        noOutputReferences();
        noInputLatency();
        noTimeStretch();
        setDerivedInstance(this);

        addParameter(DefineParam(mRate, C2_PARAMKEY_SAMPLE_RATE)
                .withDefault(new C2StreamSampleRateInfo::input(0u, 44100))
                .withFields({C2F(mRate, value).oneOf({8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000})})
                .withSetter(Setter<decltype(*mRate)>::StrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mChannels, C2_PARAMKEY_CHANNEL_COUNT)
                .withDefault(new C2StreamChannelCountInfo::input(0u, 1))
                .withFields({C2F(mChannels, value).inRange(1, MOST_CHANNELS)})
                .withSetter(Setter<decltype(*mChannels)>::StrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mBitrate, C2_PARAMKEY_BITRATE)
                .withDefault(new C2StreamBitrateInfo::output(0u, 64000))
                .withFields({C2F(mBitrate, value).inRange(8000, 960000)})
                .withSetter(Setter<decltype(*mBitrate)>::NonStrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mLargest, C2_PARAMKEY_INPUT_MAX_BUFFER_SIZE)
                .withDefault(new C2StreamMaxBufferSizeInfo::input(0u, 8192))
                .calculatedAs(oneFrame, mChannels)
                .build());
        addParameter(DefineParam(mProfile, C2_PARAMKEY_PROFILE_LEVEL)
                .withDefault(new C2StreamProfileLevelInfo::output(0u, C2Config::PROFILE_AAC_LC, C2Config::LEVEL_UNUSED))
                .withFields({C2F(mProfile, profile).oneOf({C2Config::PROFILE_AAC_LC}),
                             C2F(mProfile, level).oneOf({C2Config::LEVEL_UNUSED})})
                .withSetter(ordinary)
                .build());
    }

    int rate() const { return static_cast<int>(mRate->value); }
    int channels() const { return static_cast<int>(mChannels->value); }
    int bitrate() const { return static_cast<int>(mBitrate->value); }

private:
    static C2R ordinary(bool, C2P<C2StreamProfileLevelInfo::output> &me) {
        me.set().profile = C2Config::PROFILE_AAC_LC;
        me.set().level = C2Config::LEVEL_UNUSED;
        return C2R::Ok();
    }
    static C2R oneFrame(bool, C2P<C2StreamMaxBufferSizeInfo::input> &me, const C2P<C2StreamChannelCountInfo::input> &channels) {
        me.set().value = FRAME * sizeof(int16_t) * channels.v.value;
        return C2R::Ok();
    }

    std::shared_ptr<C2StreamSampleRateInfo::input> mRate;
    std::shared_ptr<C2StreamChannelCountInfo::input> mChannels;
    std::shared_ptr<C2StreamBitrateInfo::output> mBitrate;
    std::shared_ptr<C2StreamMaxBufferSizeInfo::input> mLargest;
    std::shared_ptr<C2StreamProfileLevelInfo::output> mProfile;
};

AacEncoder::AacEncoder(const char *name, c2_node_id_t id, const std::shared_ptr<Settings> &settings)
    : SimpleC2Component(std::make_shared<SimpleInterface<Settings>>(name, id, settings)), mSettings(settings) {}

AacEncoder::~AacEncoder() { onRelease(); }

c2_status_t AacEncoder::onInit() {
    mPacket = av_packet_alloc();
    mFrame = av_frame_alloc();
    return mPacket && mFrame ? C2_OK : C2_NO_MEMORY;
}

void AacEncoder::restart() {
    avcodec_free_context(&mEncoder);
    mDescribed = false;
    mInput.clear();
    mTimes.clear();
    mEnd = INT64_MIN;
}

c2_status_t AacEncoder::onStop() {
    restart();
    mIndex = 0;
    return C2_OK;
}

void AacEncoder::onReset() { (void)onStop(); }

void AacEncoder::onRelease() {
    restart();
    av_packet_free(&mPacket);
    av_frame_free(&mFrame);
}

c2_status_t AacEncoder::onFlush_sm() {
    restart();
    return C2_OK;
}

c2_status_t AacEncoder::drain(uint32_t mode, const std::shared_ptr<C2BlockPool> &) {
    // What is left comes with the last buffer, see process().
    return mode == DRAIN_CHAIN ? C2_OMITTED : C2_OK;
}

bool AacEncoder::open() {
    if (mEncoder) return true;
    const AVCodec *codec = avcodec_find_encoder(AV_CODEC_ID_AAC);
    mEncoder = codec ? avcodec_alloc_context3(codec) : nullptr;
    if (!mEncoder) return false;
    mRate = mSettings->rate();
    mChannels = mSettings->channels();
    mEncoder->thread_count = 1;
    mEncoder->sample_rate = mRate;
    mEncoder->sample_fmt = AV_SAMPLE_FMT_FLTP;
    mEncoder->ch_layout = layout(mChannels);
    mEncoder->time_base = {1, mRate};
    mEncoder->bit_rate = mSettings->bitrate();
    mEncoder->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;  // The description apart from the sound
    if (int error = avcodec_open2(mEncoder, codec, nullptr); error < 0 || mEncoder->frame_size != FRAME) {
        ALOGE("%d Hz with %d channels and %d bits per second is not possible: %d", mRate, mChannels, mSettings->bitrate(), error);
        avcodec_free_context(&mEncoder);
        return false;
    }
    return true;
}

int64_t AacEncoder::duration(size_t bytes) const {
    return static_cast<int64_t>(bytes / (sizeof(int16_t) * mChannels)) * 1000000 / mRate;
}

c2_status_t AacEncoder::encode(const uint8_t *data, int count, const std::shared_ptr<C2BlockPool> &pool,
                               std::vector<Piece> *pieces) {
    int error;
    if (count) {
        mSamples.resize(static_cast<size_t>(FRAME) * mChannels);
        for (int c = 0; c < mChannels; c++) {
            float *to = mSamples.data() + static_cast<size_t>(FRAME) * c;
            for (int i = 0; i < count; i++) {
                int16_t value;
                memcpy(&value, data + (static_cast<size_t>(i) * mChannels + c) * sizeof(value), sizeof(value));
                to[i] = value / 32768.f;
            }
            mFrame->data[c] = reinterpret_cast<uint8_t *>(to);
        }
        mFrame->extended_data = mFrame->data;
        mFrame->linesize[0] = FRAME * sizeof(float);
        mFrame->nb_samples = count;
        mFrame->format = AV_SAMPLE_FMT_FLTP;
        mFrame->sample_rate = mRate;
        mFrame->ch_layout = layout(mChannels);
        // The frame does not own the samples, so FFmpeg makes a copy.
        error = avcodec_send_frame(mEncoder, mFrame);
        av_frame_unref(mFrame);
    } else {
        error = avcodec_send_frame(mEncoder, nullptr);
    }
    if (error < 0) return C2_CORRUPTED;
    while ((error = avcodec_receive_packet(mEncoder, mPacket)) >= 0) {
        const size_t size = static_cast<size_t>(mPacket->size);
        std::shared_ptr<C2LinearBlock> block;
        c2_status_t status = pool->fetchLinearBlock(size, {C2MemoryUsage::CPU_READ, C2MemoryUsage::CPU_WRITE}, &block);
        if (status == C2_OK) {
            C2WriteView target = block->map().get();
            status = target.error();
            if (status == C2_OK) memcpy(target.data(), mPacket->data, size);
        }
        av_packet_unref(mPacket);
        if (status != C2_OK) return status;
        // As with Android's own encoder the sound comes out a moment later than its time says.
        int64_t time = mNext;
        if (!mTimes.empty()) {
            time = mTimes.front();
            mTimes.pop_front();
        }
        mNext = time + static_cast<int64_t>(FRAME) * 1000000 / mRate;
        pieces->push_back({createLinearBuffer(block, 0, size), time});
    }
    return error == AVERROR(EAGAIN) || error == AVERROR_EOF ? C2_OK : C2_CORRUPTED;
}

void AacEncoder::process(const std::unique_ptr<C2Work> &work, const std::shared_ptr<C2BlockPool> &pool) {
    C2FrameData &output = work->worklets.front()->output;
    work->result = C2_OK;
    work->workletsProcessed = 1u;
    output.configUpdate.clear();
    output.buffers.clear();
    output.flags = work->input.flags;
    output.ordinal = work->input.ordinal;

    const bool last = work->input.flags & C2FrameData::FLAG_END_OF_STREAM;
    if (!open()) {
        work->result = C2_CORRUPTED;
        return;
    }
    std::shared_ptr<C2Param> description;
    if (!mDescribed) {
        const size_t size = static_cast<size_t>(mEncoder->extradata_size);
        std::unique_ptr<C2StreamInitDataInfo::output> data = C2StreamInitDataInfo::output::AllocUnique(size, 0u);
        if (!data) {
            work->result = C2_NO_MEMORY;
            return;
        }
        memcpy(data->m.value, mEncoder->extradata, size);
        description = std::move(data);
        mDescribed = true;
    }

    const size_t before = mInput.size();
    int64_t time = work->input.ordinal.timestamp.peekll();
    if (!work->input.buffers.empty()) {
        C2ReadView view = work->input.buffers[0]->data().linearBlocks().front().map().get();
        if (view.error()) {
            work->result = view.error();
            return;
        }
        if (view.capacity()) {
            time = std::max(time, mEnd);  // Times that overlap would go backwards in the file
            mInput.insert(mInput.end(), view.data(), view.data() + view.capacity());
            mEnd = time + duration(view.capacity());
        }
    }
    const size_t whole = static_cast<size_t>(FRAME) * mChannels * sizeof(int16_t);
    auto when = [&](size_t at) { return at < before ? mTime + duration(at) : time + duration(at - before); };
    std::vector<Piece> pieces;
    size_t at = 0;
    c2_status_t status = C2_OK;
    while (status == C2_OK && mInput.size() - at >= whole) {
        mTimes.push_back(when(at));
        status = encode(mInput.data() + at, FRAME, pool, &pieces);
        at += whole;
    }
    mTime = when(at);
    mInput.erase(mInput.begin(), mInput.begin() + static_cast<ptrdiff_t>(at));
    if (last && status == C2_OK) {
        if (int rest = static_cast<int>(mInput.size() / (sizeof(int16_t) * mChannels))) {
            mTimes.push_back(mTime);
            status = encode(mInput.data(), rest, pool, &pieces);
        }
        if (status == C2_OK) status = encode(nullptr, 0, pool, &pieces);
        restart();  // FFmpeg takes nothing more after the end
    }
    if (status != C2_OK) {
        ALOGE("The sound could not be encoded: %d", status);
        work->result = status;
        return;
    }

    auto fill = [&](const std::unique_ptr<C2Work> &to, uint32_t flags, const Piece *piece) {
        C2FrameData &out = to->worklets.front()->output;
        out.flags = static_cast<C2FrameData::flags_t>(flags);
        out.buffers.clear();
        out.ordinal = work->input.ordinal;
        out.ordinal.frameIndex = mIndex++;
        if (piece) {
            out.ordinal.timestamp = piece->time;
            out.buffers.push_back(piece->buffer);
        }
        if (description) {
            out.configUpdate.push_back(C2Param::Copy(*description));
            description.reset();
        }
        to->workletsProcessed = 1u;
        to->result = C2_OK;
    };
    for (size_t i = 0; i + 1 < pieces.size(); i++)
        cloneAndSend(work->input.ordinal.frameIndex.peeku(), work, [&](const std::unique_ptr<C2Work> &clone) {
            fill(clone, C2FrameData::FLAG_INCOMPLETE, &pieces[i]);
        });
    fill(work, last ? C2FrameData::FLAG_END_OF_STREAM : 0, pieces.empty() ? nullptr : &pieces.back());
}

class AacEncoderFactory : public C2ComponentFactory {
public:
    c2_status_t createComponent(c2_node_id_t id, std::shared_ptr<C2Component> *component,
                                std::function<void(C2Component *)> free) override {
        *component = std::shared_ptr<C2Component>(
                new AacEncoder(NAME, id, std::make_shared<AacEncoder::Settings>(mHelper)), free);
        return C2_OK;
    }
    c2_status_t createInterface(c2_node_id_t id, std::shared_ptr<C2ComponentInterface> *interface,
                                std::function<void(C2ComponentInterface *)> free) override {
        *interface = std::shared_ptr<C2ComponentInterface>(
                new SimpleInterface<AacEncoder::Settings>(NAME, id, std::make_shared<AacEncoder::Settings>(mHelper)), free);
        return C2_OK;
    }

private:
    std::shared_ptr<C2ReflectorHelper> mHelper =
            std::static_pointer_cast<C2ReflectorHelper>(GetCodec2PlatformComponentStore()->getParamReflector());
};

}  // namespace android

__attribute__((cfi_canonical_jump_table)) extern "C" ::C2ComponentFactory *CreateCodec2Factory() {
    return new ::android::AacEncoderFactory();
}

__attribute__((cfi_canonical_jump_table)) extern "C" void DestroyCodec2Factory(::C2ComponentFactory *factory) {
    delete factory;
}
