// Calvados check: the console's audio decoder (xapu.dll, Opus) and DSP (chad.dll,
// convolution reverb), as GTA VI's audio uses them.
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <math.h>
#pragma pack(push, 1)
typedef struct { UINT32 kind, stream, sequence, options; UINT64 context; } CommandId;
typedef struct { CommandId id; UINT32 channels, init_length; const void *init; float start_pitch; UINT32 processing_length; void *processing; } Activate;
typedef struct { CommandId id; float pitch_ramp, target_pitch; UINT32 first_frame, frame_count, input_length; const uint8_t *input; UINT32 output_length; uint8_t *output; } Process;
typedef struct { CommandId id; UINT32 state; UINT64 state_data, usec; HRESULT error; UINT32 frames, output_length; uint8_t *output; float pitch; UINT32 input_length; const uint8_t *input; } ApuResult;
typedef struct { UINT32 kind, options, frames, channels, ir_floats; const float *ir; } StreamDesc;
#pragma pack(pop)
typedef struct { UINT32 process, streams, commands_per_stream, memory, frames_per_output, options; } ConnectInput;
typedef struct { void *memory; HANDLE result_event; } ConnectOutput;
typedef struct { volatile UINT32 submitted, completed, reserved; volatile HRESULT result; } Status;
typedef struct { float gains[2]; const float *input; float *output; UINT64 reserved; } DspCommand;
HRESULT XApuConnect(const ConnectInput *, ConnectOutput *, void **);
HRESULT XApuDisconnect(void *);
HRESULT XApuEnqueueCommand(void *, const void *, UINT32 *);
HRESULT XApuDequeueResult(void *, ApuResult *);
UINT32 XApuGetResultCount(void *, UINT32 *);
HRESULT XDspConnectWithMaximumStreamLimit(void *, UINT32, UINT32, UINT32, UINT32, void **);
HRESULT XDspDisconnect(void *);
HRESULT XDspActivate(void *, const StreamDesc *, const Status **, void **);
HRESULT XDspDeactivate(void *);
HRESULT XDspSubmitCommand(void *, const DspCommand *, UINT32 *);
static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL: "); printf(__VA_ARGS__); printf("\n"); } } while (0)
#define PENDING ((HRESULT)0x8AC81001)
static ApuResult next_result(void *apu, HANDLE ev) {
    ApuResult r = {0};
    for (int i = 0; i < 200; i++) {
        if (XApuDequeueResult(apu, &r) != PENDING) return r;
        WaitForSingleObject(ev, 10);
    }
    r.error = PENDING;
    return r;
}
static void opus(void) {
    ConnectInput in = {1, 4, 8, 1 << 20, 0, 8}; // Opus decode, result event
    ConnectOutput out = {0};
    void *apu = 0;
    CHECK(XApuConnect(&in, &out, &apu) == S_OK && apu && out.memory && out.result_event, "xapu connect");
    Activate act = {{1, 0, 1, 1, 0x11}, 2};
    CHECK(XApuEnqueueCommand(apu, &act, 0) == S_OK, "activate");
    // A one-frame packet: CELT fullband 20 ms, stereo, one empty frame (libopus conceals it).
    uint8_t *mem = out.memory, *packet = mem, *pcm = mem + 4096;
    packet[0] = 0xFC;
    Process p = {{3, 0, 2, 1, 0x22}, 0, 1, 0, 960, 1, packet, 960 * 8, pcm};
    CHECK(XApuEnqueueCommand(apu, &p, 0) == S_OK, "process");
    // A packet libopus refuses: code 3 with zero frames.
    uint8_t *bad = mem + 64; bad[0] = 0xFF; bad[1] = 0x00;
    Process q = {{3, 0, 3, 1, 0x33}, 0, 1, 0, 960, 2, bad, 960 * 8, pcm};
    CHECK(XApuEnqueueCommand(apu, &q, 0) == S_OK, "bad packet queued");
    ApuResult r = next_result(apu, out.result_event);
    CHECK(r.error == S_OK && r.id.context == 0x11, "activate result (%lx)", (long)r.error);
    r = next_result(apu, out.result_event);
    CHECK(r.error == S_OK && r.id.context == 0x22 && r.frames == 960 && r.output_length == 960 * 8, "decoded 960 stereo frames (err %lx, %u frames)", (long)r.error, r.frames);
    r = next_result(apu, out.result_event);
    CHECK(r.error == (HRESULT)0x8AC81008 && r.id.context == 0x33, "bad packet refused (%lx)", (long)r.error);
    CHECK(XApuDequeueResult(apu, &r) == PENDING, "no more results");
    UINT32 total = 0;
    XApuGetResultCount(apu, &total);
    CHECK(total == 3, "three results dequeued (%u)", total);
    CHECK(XApuDisconnect(apu) == S_OK, "xapu disconnect");
}
static void reverb(void) {
    static uint8_t base[1 << 16];
    void *dsp = 0;
    CHECK(XDspConnectWithMaximumStreamLimit(base, sizeof base, 4, 8, 2, &dsp) == S_OK && dsp, "chad connect");
    static float ir[2048 * 2];
    // An echo 1024 samples late (bins (-1)^k): the convolver's output, the second half of
    // its 2048-sample window, is then the block just submitted, times 2 (its inverse
    // transform scales by 2/N) times the gain.
    for (int b = 0; b < 1024; b++) { ir[2 * b] = (b & 1) ? -1.0f : 1.0f; ir[2 * b + 1] = 0.0f; }
    *(UINT32 *)&ir[2048] = 0xFFFFACE1; // the end marker
    StreamDesc d = {1, 0, 1024, 1, 4096, ir};
    const Status *st = 0; void *s = 0;
    CHECK(XDspActivate(dsp, &d, &st, &s) == S_OK && st && s, "activate convolution");
    static float in[1024], outb[1024];
    DspCommand c = {{0.5f, 0.5f}, in, outb, 0};
    UINT32 ticket = 0;
    CHECK(XDspSubmitCommand(s, &c, &ticket) == S_OK && ticket == 1, "silent block");
    for (int i = 0; i < 200 && st->completed != 1; i++) Sleep(1);
    float peak = 0;
    for (int i = 0; i < 1024; i++) peak = fmaxf(peak, fabsf(outb[i]));
    CHECK(st->completed == 1 && st->result == S_OK && peak == 0, "silence in, silence out (peak %g)", peak);
    for (int i = 0; i < 1024; i++) in[i] = sinf(i * 0.05f);
    float worst = 0;
    for (UINT32 k = 2; k <= 4; k++) {
        for (int i = 0; i < 1024; i++) in[i] = sinf((i + 1024 * k) * 0.05f);
        CHECK(XDspSubmitCommand(s, &c, &ticket) == S_OK && ticket == k, "block %u", k);
        for (int i = 0; i < 200 && st->completed != k; i++) Sleep(1);
        for (int i = 0; i < 1024; i++) worst = fmaxf(worst, isfinite(outb[i]) ? fabsf(outb[i] - in[i]) : 1e9f);
    }
    CHECK(st->completed == 4 && st->result == S_OK && worst < 0.02f, "the echo returns each block (worst error %g)", worst);
    StreamDesc bad = {1, 0, 333, 1, 0, 0};
    const Status *st2; void *s2;
    CHECK(XDspActivate(dsp, &bad, &st2, &s2) == E_INVALIDARG, "an odd block size is refused");
    CHECK(XDspDeactivate(s) == S_OK && XDspDisconnect(dsp) == S_OK, "chad teardown");
}
int main(void) {
    opus();
    reverb();
    printf(fails ? "AUDIO TEST FAILED (%d)\n" : "AUDIO TEST PASSED\n", fails);
    return fails != 0;
}
