#define LOG_TAG "AacDecoder"
#include "Decoder.h"

#include <C2PlatformSupport.h>
#include <SimpleC2Interface.h>
#include <log/log.h>
#include <media/stagefright/foundation/MediaDefs.h>

#include <algorithm>
#include <cmath>
#include <cstring>

extern "C" {
#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
#include <libavutil/mem.h>
}

namespace android {

namespace {
constexpr char NAME[] = "c2.android.aac.decoder";
constexpr int MOST_CHANNELS = 8;

int16_t sample(float value) {
    // Not a number becomes silence
    if (!(value > -1.f)) return value <= -1.f ? INT16_MIN : 0;
    return value >= 1.f ? INT16_MAX : static_cast<int16_t>(std::lrintf(value * 32767.f));
}

// The places of the loudspeakers, as AudioFormat of Android numbers them: like FFmpeg, but from the third bit on.
uint32_t speakers(const AVChannelLayout &layout, int channels) {
    if (channels == 1) return 0x4;
    if (channels == 2) return 0xc;
    if (layout.order != AV_CHANNEL_ORDER_NATIVE) return 0;
    uint64_t mask = layout.u.mask;
    // Android knows sound from the sides only together with sound from the back
    if (!(mask & (AV_CH_SIDE_LEFT | AV_CH_SIDE_RIGHT)) || (mask & (AV_CH_BACK_LEFT | AV_CH_BACK_RIGHT)))
        return static_cast<uint32_t>(mask << 2);
    mask &= ~(AV_CH_SIDE_LEFT | AV_CH_SIDE_RIGHT);
    return static_cast<uint32_t>((mask | AV_CH_BACK_LEFT | AV_CH_BACK_RIGHT) << 2);
}
}  // namespace

class AacDecoder::Settings : public SimpleInterface<void>::BaseParams {
public:
    explicit Settings(const std::shared_ptr<C2ReflectorHelper> &helper)
        : SimpleInterface<void>::BaseParams(helper, NAME, C2Component::KIND_DECODER, C2Component::DOMAIN_AUDIO,
                                            MEDIA_MIMETYPE_AUDIO_AAC) {
        noPrivateBuffers();
        noInputReferences();
        noOutputReferences();
        noInputLatency();
        noTimeStretch();
        setDerivedInstance(this);

        addParameter(DefineParam(mRate, C2_PARAMKEY_SAMPLE_RATE)
                .withDefault(new C2StreamSampleRateInfo::output(0u, 44100))
                .withFields({C2F(mRate, value).oneOf({7350, 8000, 11025, 12000, 16000, 22050, 24000, 32000,
                                                     44100, 48000, 64000, 88200, 96000})})
                .withSetter(Setter<decltype(*mRate)>::NonStrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mChannels, C2_PARAMKEY_CHANNEL_COUNT)
                .withDefault(new C2StreamChannelCountInfo::output(0u, 1))
                .withFields({C2F(mChannels, value).inRange(1, MOST_CHANNELS)})
                .withSetter(Setter<decltype(*mChannels)>::StrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mMostChannels, C2_PARAMKEY_MAX_CHANNEL_COUNT)
                .withDefault(new C2StreamMaxChannelCountInfo::input(0u, MOST_CHANNELS))
                .withFields({C2F(mMostChannels, value).inRange(1, MOST_CHANNELS)})
                .withSetter(Setter<decltype(*mMostChannels)>::StrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mSpeakers, C2_PARAMKEY_CHANNEL_MASK)
                .withDefault(new C2StreamChannelMaskInfo::output(0u, 0))
                .withFields({C2F(mSpeakers, value).inRange(0, 4294967292)})
                .withSetter(Setter<decltype(*mSpeakers)>::StrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mBitrate, C2_PARAMKEY_BITRATE)
                .withDefault(new C2StreamBitrateInfo::input(0u, 64000))
                .withFields({C2F(mBitrate, value).inRange(8000, 960000)})
                .withSetter(Setter<decltype(*mBitrate)>::NonStrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mLargest, C2_PARAMKEY_INPUT_MAX_BUFFER_SIZE)
                .withConstValue(new C2StreamMaxBufferSizeInfo::input(0u, 8192))
                .build());
        addParameter(DefineParam(mPackaging, C2_PARAMKEY_AAC_PACKAGING)
                .withDefault(new C2StreamAacFormatInfo::input(0u, C2Config::AAC_PACKAGING_RAW))
                .withFields({C2F(mPackaging, value).oneOf({C2Config::AAC_PACKAGING_RAW, C2Config::AAC_PACKAGING_ADTS})})
                .withSetter(Setter<decltype(*mPackaging)>::StrictValueWithNoDeps)
                .build());
        addParameter(DefineParam(mProfile, C2_PARAMKEY_PROFILE_LEVEL)
                .withDefault(new C2StreamProfileLevelInfo::input(0u, C2Config::PROFILE_AAC_LC, C2Config::LEVEL_UNUSED))
                .withFields({C2F(mProfile, profile).oneOf({C2Config::PROFILE_AAC_LC, C2Config::PROFILE_AAC_HE,
                                                          C2Config::PROFILE_AAC_HE_PS, C2Config::PROFILE_AAC_LD,
                                                          C2Config::PROFILE_AAC_ELD, C2Config::PROFILE_AAC_XHE}),
                             C2F(mProfile, level).oneOf({C2Config::LEVEL_UNUSED})})
                .withSetter(anyProfile)
                .build());
    }

    int mostChannels() const { return static_cast<int>(mMostChannels->value); }

private:
    static C2R anyProfile(bool, C2P<C2StreamProfileLevelInfo::input> &) { return C2R::Ok(); }

    std::shared_ptr<C2StreamSampleRateInfo::output> mRate;
    std::shared_ptr<C2StreamChannelCountInfo::output> mChannels;
    std::shared_ptr<C2StreamMaxChannelCountInfo::input> mMostChannels;
    std::shared_ptr<C2StreamChannelMaskInfo::output> mSpeakers;
    std::shared_ptr<C2StreamBitrateInfo::input> mBitrate;
    std::shared_ptr<C2StreamMaxBufferSizeInfo::input> mLargest;
    std::shared_ptr<C2StreamAacFormatInfo::input> mPackaging;
    std::shared_ptr<C2StreamProfileLevelInfo::input> mProfile;
};

AacDecoder::AacDecoder(const char *name, c2_node_id_t id, const std::shared_ptr<Settings> &settings)
    : SimpleC2Component(std::make_shared<SimpleInterface<Settings>>(name, id, settings)), mSettings(settings) {}

AacDecoder::~AacDecoder() { onRelease(); }

c2_status_t AacDecoder::onInit() {
    mPacket = av_packet_alloc();
    mFrame = av_frame_alloc();
    return mPacket && mFrame ? C2_OK : C2_NO_MEMORY;
}

// The app sends the description of the sound again after a stop, but not after a flush.
c2_status_t AacDecoder::onStop() {
    close();
    mConfig.clear();
    mToldRate = mToldChannels = 0;
    mLastSize = 0;
    return C2_OK;
}

void AacDecoder::onReset() { (void)onStop(); }

void AacDecoder::onRelease() {
    close();
    av_packet_free(&mPacket);
    av_frame_free(&mFrame);
}

c2_status_t AacDecoder::onFlush_sm() {
    if (mDecoder) avcodec_flush_buffers(mDecoder);
    return C2_OK;
}

c2_status_t AacDecoder::drain(uint32_t mode, const std::shared_ptr<C2BlockPool> &) {
    // Every buffer is answered at once, nothing is left over.
    return mode == DRAIN_CHAIN ? C2_OMITTED : C2_OK;
}

void AacDecoder::close() { avcodec_free_context(&mDecoder); }

bool AacDecoder::open() {
    if (mDecoder) return true;
    const AVCodec *codec = avcodec_find_decoder(AV_CODEC_ID_AAC);
    mDecoder = codec ? avcodec_alloc_context3(codec) : nullptr;
    if (!mDecoder) return false;
    mDecoder->thread_count = 1;
    // Without a description every packet has a header of its own (ADTS), FFmpeg sees that.
    if (!mConfig.empty()) {
        mDecoder->extradata = static_cast<uint8_t *>(av_mallocz(mConfig.size() + AV_INPUT_BUFFER_PADDING_SIZE));
        if (!mDecoder->extradata) return close(), false;
        memcpy(mDecoder->extradata, mConfig.data(), mConfig.size());
        mDecoder->extradata_size = static_cast<int>(mConfig.size());
    }
    if (int error = avcodec_open2(mDecoder, codec, nullptr); error < 0) {
        ALOGE("The description of the sound is not usable: %d", error);
        return close(), false;
    }
    return true;
}

void AacDecoder::append(const AVFrame *frame) {
    const int channels = frame->ch_layout.nb_channels, count = frame->nb_samples;
    if (frame->format != AV_SAMPLE_FMT_FLTP || channels < 1 || channels > MOST_CHANNELS || count < 1) return;
    auto *const *from = reinterpret_cast<const float *const *>(frame->extended_data);
    const int most = mSettings->mostChannels(), to = channels <= most ? channels : std::min(most, 2);
    if (mRate != frame->sample_rate || mChannels != to) mSamples.clear();  // One buffer has one format
    mRate = frame->sample_rate;
    mChannels = to;
    mSpeakers = speakers(frame->ch_layout, to);
    size_t at = mSamples.size();
    mSamples.resize(at + static_cast<size_t>(count) * to);
    if (to == channels) {
        for (int i = 0; i < count; i++)
            for (int c = 0; c < channels; c++) mSamples[at++] = sample(from[c][i]);
        return;
    }
    // Fewer loudspeakers than channels: left stays left, the middle goes to both sides.
    float left[MOST_CHANNELS] = {}, right[MOST_CHANNELS] = {}, sumLeft = 0, sumRight = 0;
    for (int c = 0; c < channels; c++) {
        switch (av_channel_layout_channel_from_index(&frame->ch_layout, c)) {
            case AV_CHAN_FRONT_LEFT: left[c] = 1; break;
            case AV_CHAN_FRONT_RIGHT: right[c] = 1; break;
            case AV_CHAN_LOW_FREQUENCY: break;
            case AV_CHAN_BACK_LEFT: case AV_CHAN_SIDE_LEFT: case AV_CHAN_FRONT_LEFT_OF_CENTER: left[c] = 0.707f; break;
            case AV_CHAN_BACK_RIGHT: case AV_CHAN_SIDE_RIGHT: case AV_CHAN_FRONT_RIGHT_OF_CENTER: right[c] = 0.707f; break;
            default: left[c] = right[c] = 0.707f; break;
        }
        sumLeft += left[c];
        sumRight += right[c];
    }
    const float loudest = std::max({sumLeft, sumRight, 1.f});
    for (int i = 0; i < count; i++) {
        float l = 0, r = 0;
        for (int c = 0; c < channels; c++) {
            l += from[c][i] * left[c];
            r += from[c][i] * right[c];
        }
        if (to == 1) {
            mSamples[at++] = sample((l + r) / (2 * loudest));
        } else {
            mSamples[at++] = sample(l / loudest);
            mSamples[at++] = sample(r / loudest);
        }
    }
}

bool AacDecoder::decode(const uint8_t *data, size_t size) {
    // FFmpeg copies the data, because the packet does not own it, and adds the room that it needs at the end.
    mPacket->data = const_cast<uint8_t *>(data);
    mPacket->size = static_cast<int>(size);
    int error = avcodec_send_packet(mDecoder, mPacket);
    mPacket->data = nullptr;
    mPacket->size = 0;
    while (error >= 0 && (error = avcodec_receive_frame(mDecoder, mFrame)) >= 0) {
        append(mFrame);
        av_frame_unref(mFrame);
    }
    return error == AVERROR(EAGAIN);
}

// Whether the sound is stretched to a higher rate is only known after the first packet.
bool AacDecoder::announce(const std::unique_ptr<C2Work> &work) {
    if (mRate == mToldRate && mChannels == mToldChannels) return true;
    C2StreamSampleRateInfo::output rate(0u, mRate);
    C2StreamChannelCountInfo::output channels(0u, mChannels);
    C2StreamChannelMaskInfo::output places(0u, mSpeakers);
    std::vector<std::unique_ptr<C2SettingResult>> failures;
    if (mSettings->config({&rate, &channels, &places}, C2_MAY_BLOCK, &failures) != C2_OK) return false;
    auto &update = work->worklets.front()->output.configUpdate;
    update.push_back(C2Param::Copy(rate));
    update.push_back(C2Param::Copy(channels));
    update.push_back(C2Param::Copy(places));
    mToldRate = mRate;
    mToldChannels = mChannels;
    return true;
}

void AacDecoder::process(const std::unique_ptr<C2Work> &work, const std::shared_ptr<C2BlockPool> &pool) {
    C2FrameData &output = work->worklets.front()->output;
    work->result = C2_OK;
    work->workletsProcessed = 1u;
    output.configUpdate.clear();
    output.buffers.clear();
    output.flags = work->input.flags;
    output.ordinal = work->input.ordinal;

    C2ReadView view = mDummyReadView;
    size_t size = 0;
    if (!work->input.buffers.empty()) {
        view = work->input.buffers[0]->data().linearBlocks().front().map().get();
        size = view.capacity();
        if (size && view.error()) {
            work->result = view.error();
            return;
        }
    }
    if (!size) return;
    if (work->input.flags & C2FrameData::FLAG_CODEC_CONFIG) {
        close();
        mConfig.assign(view.data(), view.data() + size);
        if (!open()) work->result = C2_CORRUPTED;
        return;
    }
    if (!open()) {
        work->result = C2_CORRUPTED;
        return;
    }
    mSamples.clear();
    if (!decode(view.data(), size) && mSamples.empty()) {
        // As in Android: a broken packet is silence, the rest of the file plays on
        ALOGW("A packet of %zu bytes is damaged", size);
        mSamples.assign(mLastSize, 0);
    }
    if (mSamples.empty()) return;
    mLastSize = mSamples.size();
    if (!announce(work)) {
        ALOGE("%d Hz with %d channels is not possible", mRate, mChannels);
        work->result = C2_CORRUPTED;
        return;
    }
    std::shared_ptr<C2LinearBlock> block;
    const size_t bytes = mSamples.size() * sizeof(int16_t);
    if (pool->fetchLinearBlock(bytes, {C2MemoryUsage::CPU_READ, C2MemoryUsage::CPU_WRITE}, &block) != C2_OK) {
        work->result = C2_NO_MEMORY;
        return;
    }
    C2WriteView target = block->map().get();
    if (target.error()) {
        work->result = target.error();
        return;
    }
    memcpy(target.data(), mSamples.data(), bytes);
    output.buffers.push_back(createLinearBuffer(block, 0, bytes));
}

class AacFactory : public C2ComponentFactory {
public:
    c2_status_t createComponent(c2_node_id_t id, std::shared_ptr<C2Component> *component,
                                std::function<void(C2Component *)> free) override {
        *component = std::shared_ptr<C2Component>(
                new AacDecoder(NAME, id, std::make_shared<AacDecoder::Settings>(mHelper)), free);
        return C2_OK;
    }
    c2_status_t createInterface(c2_node_id_t id, std::shared_ptr<C2ComponentInterface> *interface,
                                std::function<void(C2ComponentInterface *)> free) override {
        *interface = std::shared_ptr<C2ComponentInterface>(
                new SimpleInterface<AacDecoder::Settings>(NAME, id, std::make_shared<AacDecoder::Settings>(mHelper)), free);
        return C2_OK;
    }

private:
    std::shared_ptr<C2ReflectorHelper> mHelper =
            std::static_pointer_cast<C2ReflectorHelper>(GetCodec2PlatformComponentStore()->getParamReflector());
};

}  // namespace android

__attribute__((cfi_canonical_jump_table)) extern "C" ::C2ComponentFactory *CreateCodec2Factory() {
    return new ::android::AacFactory();
}

__attribute__((cfi_canonical_jump_table)) extern "C" void DestroyCodec2Factory(::C2ComponentFactory *factory) {
    delete factory;
}
