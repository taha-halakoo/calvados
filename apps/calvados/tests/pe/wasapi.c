// Calvados check: WASAPI on CoreAudio (MMDeviceEnumerator, IMMDevice, IPropertyStore,
// IAudioClient / IAudioClient2, IAudioRenderClient, IAudioClock, ISimpleAudioVolume),
// as FMOD uses it to output sound.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <propsys.h>
#include <functiondiscoverykeys_devpkey.h>
#include <ksmedia.h>
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL: "); printf(__VA_ARGS__); printf("\n"); } } while (0)

int main(void) {
    CHECK(CoInitializeEx(NULL, COINIT_MULTITHREADED) == S_OK, "CoInitializeEx");

    IMMDeviceEnumerator *en = NULL;
    HRESULT hr = CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)&en);
    CHECK(hr == S_OK && en != NULL, "CoCreateInstance MMDeviceEnumerator (hr=0x%lx)", (long)hr);
    if (!en) return 1;

    // Enumerate render endpoints (1) and capture endpoints (0).
    IMMDeviceCollection *coll = NULL;
    UINT count = 99;
    CHECK(IMMDeviceEnumerator_EnumAudioEndpoints(en, eRender, DEVICE_STATE_ACTIVE, &coll) == S_OK && coll, "EnumAudioEndpoints render");
    CHECK(IMMDeviceCollection_GetCount(coll, &count) == S_OK && count == 1, "render count (%u)", count);
    IMMDevice *item0 = NULL;
    CHECK(IMMDeviceCollection_Item(coll, 0, &item0) == S_OK && item0, "collection Item(0)");
    IMMDevice *oob = NULL;
    CHECK(IMMDeviceCollection_Item(coll, 1, &oob) == E_INVALIDARG, "collection Item(1) OOB");
    IMMDevice_Release(item0);
    IMMDeviceCollection_Release(coll);

    coll = NULL;
    CHECK(IMMDeviceEnumerator_EnumAudioEndpoints(en, eCapture, DEVICE_STATE_ACTIVE, &coll) == S_OK && coll, "EnumAudioEndpoints capture");
    CHECK(IMMDeviceCollection_GetCount(coll, &count) == S_OK && count == 0, "capture count (%u)", count);
    IMMDeviceCollection_Release(coll);

    // Default render endpoint, ID, state, property store.
    IMMDevice *dev = NULL;
    CHECK(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, eRender, eConsole, &dev) == S_OK && dev, "GetDefaultAudioEndpoint");
    DWORD state = 0;
    CHECK(IMMDevice_GetState(dev, &state) == S_OK && state == DEVICE_STATE_ACTIVE, "GetState (%lu)", (unsigned long)state);
    LPWSTR dev_id = NULL;
    CHECK(IMMDevice_GetId(dev, &dev_id) == S_OK && dev_id && dev_id[0] != 0, "GetId");
    IMMDevice *by_id = NULL;
    CHECK(IMMDeviceEnumerator_GetDevice(en, dev_id, &by_id) == S_OK && by_id, "GetDevice(id)");
    IMMDevice_Release(by_id);
    CoTaskMemFree(dev_id);

    IPropertyStore *ps = NULL;
    CHECK(IMMDevice_OpenPropertyStore(dev, STGM_READ, &ps) == S_OK && ps, "OpenPropertyStore");
    PROPVARIANT pv;
    memset(&pv, 0, sizeof pv);
    CHECK(IPropertyStore_GetValue(ps, &PKEY_Device_FriendlyName, &pv) == S_OK && pv.vt == VT_LPWSTR && pv.pwszVal && pv.pwszVal[0], "PKEY_Device_FriendlyName");
    CHECK(PropVariantClear(&pv) == S_OK && pv.vt == VT_EMPTY, "PropVariantClear friendly name");
    CHECK(IPropertyStore_GetValue(ps, &PKEY_AudioEngine_DeviceFormat, &pv) == S_OK && pv.vt == VT_BLOB && pv.blob.cbSize == sizeof(WAVEFORMATEXTENSIBLE), "PKEY_AudioEngine_DeviceFormat");
    CHECK(PropVariantClear(&pv) == S_OK && pv.vt == VT_EMPTY, "PropVariantClear device format");
    IPropertyStore_Release(ps);

    // Activate IAudioClient2.
    IAudioClient2 *ac = NULL;
    CHECK(IMMDevice_Activate(dev, &IID_IAudioClient2, CLSCTX_ALL, NULL, (void **)&ac) == S_OK && ac, "Activate IAudioClient2");
    WAVEFORMATEX *mix = NULL;
    CHECK(IAudioClient2_GetMixFormat(ac, &mix) == S_OK && mix, "GetMixFormat");
    CHECK(mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE && mix->nChannels == 2 && mix->nSamplesPerSec == 48000 && mix->wBitsPerSample == 32,
          "mix format (tag=0x%x ch=%u rate=%lu bits=%u)", mix->wFormatTag, mix->nChannels, (unsigned long)mix->nSamplesPerSec, mix->wBitsPerSample);

    WAVEFORMATEX *closest = NULL;
    CHECK(IAudioClient2_IsFormatSupported(ac, AUDCLNT_SHAREMODE_SHARED, mix, &closest) == S_OK && closest == NULL, "IsFormatSupported mix");

    REFERENCE_TIME def_p = 0, min_p = 0;
    CHECK(IAudioClient2_GetDevicePeriod(ac, &def_p, &min_p) == S_OK && def_p == 100000 && min_p > 0, "GetDevicePeriod (%lld, %lld)", (long long)def_p, (long long)min_p);

    BOOL offload = TRUE;
    CHECK(IAudioClient2_IsOffloadCapable(ac, AudioCategory_GameEffects, &offload) == S_OK && !offload, "IsOffloadCapable");

    // Initialize shared event-driven stream (40 ms buffer = 1920 frames).
    hr = IAudioClient2_Initialize(ac, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 400000, 0, mix, NULL);
    CHECK(hr == S_OK, "IAudioClient::Initialize (hr=0x%lx)", (long)hr);
    CoTaskMemFree(mix);

    UINT32 buf_frames = 0;
    CHECK(IAudioClient2_GetBufferSize(ac, &buf_frames) == S_OK && buf_frames >= 1920, "GetBufferSize (%u)", buf_frames);

    HANDLE ev = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(ev != NULL && IAudioClient2_SetEventHandle(ac, ev) == S_OK, "SetEventHandle");

    IAudioRenderClient *rc = NULL;
    IAudioClock *clk = NULL;
    ISimpleAudioVolume *vol = NULL;
    CHECK(IAudioClient2_GetService(ac, &IID_IAudioRenderClient, (void **)&rc) == S_OK && rc, "GetService IAudioRenderClient");
    CHECK(IAudioClient2_GetService(ac, &IID_IAudioClock, (void **)&clk) == S_OK && clk, "GetService IAudioClock");
    CHECK(IAudioClient2_GetService(ac, &IID_ISimpleAudioVolume, (void **)&vol) == S_OK && vol, "GetService ISimpleAudioVolume");

    // Volume / mute controls.
    float level = -1.0f;
    BOOL muted = TRUE;
    CHECK(ISimpleAudioVolume_SetMasterVolume(vol, 0.25f, NULL) == S_OK, "SetMasterVolume");
    CHECK(ISimpleAudioVolume_GetMasterVolume(vol, &level) == S_OK && level > 0.24f && level < 0.26f, "GetMasterVolume (%f)", level);
    CHECK(ISimpleAudioVolume_SetMute(vol, TRUE, NULL) == S_OK, "SetMute(TRUE)");
    CHECK(ISimpleAudioVolume_GetMute(vol, &muted) == S_OK && muted == TRUE, "GetMute(TRUE)");
    // Keep muted during automated test so speakers stay silent while still exercising the ring & AudioUnit!

    UINT64 freq = 0;
    CHECK(IAudioClock_GetFrequency(clk, &freq) == S_OK && freq == 48000, "IAudioClock::GetFrequency (%llu)", (unsigned long long)freq);

    // Start, wait for event, push 480 frames (10 ms), verify ring drains and clock advances.
    CHECK(IAudioClient2_Start(ac) == S_OK, "Start");
    CHECK(WaitForSingleObject(ev, 500) == WAIT_OBJECT_0, "event signaled on start");

    BYTE *data = NULL;
    CHECK(IAudioRenderClient_GetBuffer(rc, 480, &data) == S_OK && data != NULL, "GetBuffer(480)");
    float *pcm = (float *)data;
    for (int i = 0; i < 480 * 2; i++) pcm[i] = 0.0f;
    CHECK(IAudioRenderClient_ReleaseBuffer(rc, 480, AUDCLNT_BUFFERFLAGS_SILENT) == S_OK, "ReleaseBuffer(480)");

    // Wait up to 400 ms for playback position to advance (draining the queued frames).
    UINT64 pos = 0, qpc = 0;
    for (int i = 0; i < 40; i++) {
        Sleep(10);
        IAudioClock_GetPosition(clk, &pos, &qpc);
        if (pos > 0) break;
    }
    CHECK(pos > 0, "IAudioClock::GetPosition advanced (%llu)", (unsigned long long)pos);

    // Verify next period event fires.
    CHECK(WaitForSingleObject(ev, 500) == WAIT_OBJECT_0, "periodic event signaled");

    CHECK(IAudioClient2_Stop(ac) == S_OK, "Stop");
    CHECK(IAudioClient2_Reset(ac) == S_OK, "Reset");
    UINT32 pad = 99;
    CHECK(IAudioClient2_GetCurrentPadding(ac, &pad) == S_OK && pad == 0, "padding 0 after Reset (%u)", pad);

    ISimpleAudioVolume_Release(vol);
    IAudioClock_Release(clk);
    IAudioRenderClient_Release(rc);
    IAudioClient2_Release(ac);
    CloseHandle(ev);
    IMMDevice_Release(dev);
    IMMDeviceEnumerator_Release(en);

    if (fails) {
        printf("WASAPI TEST FAILED (%d)\n", fails);
        return 1;
    }
    printf("WASAPI TEST PASSED\n");
    return 0;
}
