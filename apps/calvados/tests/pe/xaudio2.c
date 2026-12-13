// Calvados check: XAudio2_9.dll (imported by ordinal #1, XAudio2Create) backed by CoreAudio.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <xaudio2.h>
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL: "); printf(__VA_ARGS__); printf("\n"); } } while (0)

typedef struct {
    const IXAudio2VoiceCallbackVtbl *lpVtbl;
    volatile LONG started;
    volatile LONG ended;
    volatile LONG stream_ended;
    void *last_ctx;
} TestCb;

static void STDMETHODCALLTYPE cb_pass_start(IXAudio2VoiceCallback *t, UINT32 b) { (void)t; (void)b; }
static void STDMETHODCALLTYPE cb_pass_end(IXAudio2VoiceCallback *t) { (void)t; }
static void STDMETHODCALLTYPE cb_stream_end(IXAudio2VoiceCallback *t) {
    InterlockedIncrement(&((TestCb *)t)->stream_ended);
}
static void STDMETHODCALLTYPE cb_buf_start(IXAudio2VoiceCallback *t, void *ctx) {
    ((TestCb *)t)->last_ctx = ctx;
    InterlockedIncrement(&((TestCb *)t)->started);
}
static void STDMETHODCALLTYPE cb_buf_end(IXAudio2VoiceCallback *t, void *ctx) {
    ((TestCb *)t)->last_ctx = ctx;
    InterlockedIncrement(&((TestCb *)t)->ended);
}
static void STDMETHODCALLTYPE cb_loop_end(IXAudio2VoiceCallback *t, void *ctx) { (void)t; (void)ctx; }
static void STDMETHODCALLTYPE cb_error(IXAudio2VoiceCallback *t, void *ctx, HRESULT hr) { (void)t; (void)ctx; (void)hr; }

static const IXAudio2VoiceCallbackVtbl CB_VTBL = {
    cb_pass_start, cb_pass_end, cb_stream_end, cb_buf_start, cb_buf_end, cb_loop_end, cb_error
};

int main(void) {
    IXAudio2 *xa = NULL;
    HRESULT hr = XAudio2Create(&xa, 0, XAUDIO2_DEFAULT_PROCESSOR);
    CHECK(hr == S_OK && xa != NULL, "XAudio2Create (hr=0x%lx)", (long)hr);
    if (!xa) return 1;

    IXAudio2MasteringVoice *mv = NULL;
    hr = IXAudio2_CreateMasteringVoice(xa, &mv, XAUDIO2_DEFAULT_CHANNELS, XAUDIO2_DEFAULT_SAMPLERATE, 0, NULL, NULL, AudioCategory_GameEffects);
    CHECK(hr == S_OK && mv != NULL, "CreateMasteringVoice (hr=0x%lx)", (long)hr);

    XAUDIO2_VOICE_DETAILS vd = {0};
    IXAudio2MasteringVoice_GetVoiceDetails(mv, &vd);
    CHECK(vd.InputChannels == 2 && vd.InputSampleRate == 48000, "mastering details (%u ch, %u Hz)", vd.InputChannels, vd.InputSampleRate);
    DWORD mask = 0;
    CHECK(IXAudio2MasteringVoice_GetChannelMask(mv, &mask) == S_OK && mask == 3, "mastering channel mask (0x%lx)", (unsigned long)mask);
    // Mute master during automated test.
    CHECK(IXAudio2MasteringVoice_SetVolume(mv, 0.0f, XAUDIO2_COMMIT_NOW) == S_OK, "mastering SetVolume");
    float vol = -1.0f;
    IXAudio2MasteringVoice_GetVolume(mv, &vol);
    CHECK(vol == 0.0f, "mastering GetVolume (%f)", vol);

    IXAudio2SubmixVoice *sm = NULL;
    CHECK(IXAudio2_CreateSubmixVoice(xa, &sm, 2, 48000, 0, 0, NULL, NULL) == S_OK && sm != NULL, "CreateSubmixVoice");
    IXAudio2SubmixVoice_DestroyVoice(sm);

    WAVEFORMATEX wf = {0};
    wf.wFormatTag = WAVE_FORMAT_IEEE_FLOAT;
    wf.nChannels = 2;
    wf.nSamplesPerSec = 48000;
    wf.wBitsPerSample = 32;
    wf.nBlockAlign = 8;
    wf.nAvgBytesPerSec = 48000 * 8;

    TestCb cb = { &CB_VTBL, 0, 0, 0, NULL };
    IXAudio2SourceVoice *sv = NULL;
    hr = IXAudio2_CreateSourceVoice(xa, &sv, &wf, 0, 2.0f, (IXAudio2VoiceCallback *)&cb, NULL, NULL);
    CHECK(hr == S_OK && sv != NULL, "CreateSourceVoice (hr=0x%lx)", (long)hr);

    static float samples[480 * 2]; // 10 ms stereo silence
    memset(samples, 0, sizeof samples);
    void *tag = (void *)0x12345678ULL;
    XAUDIO2_BUFFER buf = {0};
    buf.Flags = XAUDIO2_END_OF_STREAM;
    buf.AudioBytes = sizeof samples;
    buf.pAudioData = (const BYTE *)samples;
    buf.pContext = tag;

    CHECK(IXAudio2SourceVoice_SubmitSourceBuffer(sv, &buf, NULL) == S_OK, "SubmitSourceBuffer");
    XAUDIO2_VOICE_STATE st = {0};
    IXAudio2SourceVoice_GetState(sv, &st, 0);
    CHECK(st.BuffersQueued == 1 && st.pCurrentBufferContext == tag, "queued state (%u, %p)", st.BuffersQueued, st.pCurrentBufferContext);

    CHECK(IXAudio2SourceVoice_Start(sv, 0, XAUDIO2_COMMIT_NOW) == S_OK, "SourceVoice Start");
    for (int i = 0; i < 60 && !cb.stream_ended; i++) {
        Sleep(10);
    }
    CHECK(cb.started == 1 && cb.ended == 1 && cb.stream_ended == 1 && cb.last_ctx == tag,
          "callbacks (start=%ld end=%ld stream=%ld ctx=%p)", (long)cb.started, (long)cb.ended, (long)cb.stream_ended, cb.last_ctx);

    IXAudio2SourceVoice_GetState(sv, &st, 0);
    CHECK(st.BuffersQueued == 0 && st.SamplesPlayed >= 480, "played state (queued=%u played=%llu)", st.BuffersQueued, (unsigned long long)st.SamplesPlayed);

    IXAudio2SourceVoice_DestroyVoice(sv);
    IXAudio2MasteringVoice_DestroyVoice(mv);
    IXAudio2_StopEngine(xa);
    IXAudio2_Release(xa);

    if (fails) {
        printf("XAUDIO2 TEST FAILED (%d)\n", fails);
        return 1;
    }
    printf("XAUDIO2 TEST PASSED\n");
    return 0;
}
