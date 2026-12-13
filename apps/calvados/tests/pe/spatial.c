// Calvados check: Windows Spatial Audio on CoreAudio
// (IMMDevice::Activate(IID_ISpatialAudioClient) -> IAudioFormatEnumerator ->
// ISpatialAudioObjectRenderStream -> ISpatialAudioObject), as GTA VI uses it.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <spatialaudioclient.h>
#include <propsys.h>
#include <stdio.h>
#include <string.h>
#include <math.h>

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL: "); printf(__VA_ARGS__); printf("\n"); } } while (0)

int main(void) {
    CHECK(CoInitializeEx(NULL, COINIT_MULTITHREADED) == S_OK, "CoInitializeEx");

    IMMDeviceEnumerator *en = NULL;
    HRESULT hr = CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)&en);
    CHECK(hr == S_OK && en != NULL, "CoCreateInstance MMDeviceEnumerator (hr=0x%lx)", (long)hr);
    if (!en) return 1;

    IMMDevice *dev = NULL;
    CHECK(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, eRender, eConsole, &dev) == S_OK && dev, "GetDefaultAudioEndpoint");
    if (!dev) return 1;

    // Verify PKEY_AudioEndpoint_FormFactor via IPropertyStore (GTA VI queries it).
    IPropertyStore *ps = NULL;
    CHECK(IMMDevice_OpenPropertyStore(dev, STGM_READ, &ps) == S_OK && ps, "OpenPropertyStore");
    if (ps) {
        PROPERTYKEY pkey_ff = {
            {0x1da5d803, 0xd492, 0x4edd, {0x8c, 0x23, 0xe0, 0xc0, 0xff, 0xee, 0x7f, 0x0e}},
            0
        };
        PROPVARIANT pv;
        memset(&pv, 0, sizeof pv);
        CHECK(IPropertyStore_GetValue(ps, &pkey_ff, &pv) == S_OK && pv.vt == VT_UI4 && pv.ulVal == 1,
              "PKEY_AudioEndpoint_FormFactor (vt=%u val=%lu)", pv.vt, (unsigned long)pv.ulVal);
        IPropertyStore_Release(ps);
    }

    // Activate ISpatialAudioClient on the default render endpoint.
    ISpatialAudioClient *sac = NULL;
    hr = IMMDevice_Activate(dev, &IID_ISpatialAudioClient, CLSCTX_INPROC_SERVER, NULL, (void **)&sac);
    CHECK(hr == S_OK && sac != NULL, "IMMDevice::Activate(IID_ISpatialAudioClient) hr=0x%lx", (long)hr);
    if (!sac) return 1;

    // Query static positions, native mask, max dynamic count, and stream availability.
    float x = 0, y = 0, z = 0;
    CHECK(ISpatialAudioClient_GetStaticObjectPosition(sac, AudioObjectType_FrontLeft, &x, &y, &z) == S_OK && x < 0.0f && z < 0.0f,
          "GetStaticObjectPosition(FL) = (%f, %f, %f)", x, y, z);
    CHECK(ISpatialAudioClient_GetStaticObjectPosition(sac, AudioObjectType_FrontRight, &x, &y, &z) == S_OK && x > 0.0f && z < 0.0f,
          "GetStaticObjectPosition(FR) = (%f, %f, %f)", x, y, z);
    CHECK(ISpatialAudioClient_GetStaticObjectPosition(sac, AudioObjectType_FrontCenter, &x, &y, &z) == S_OK && fabsf(x) < 1e-4f && z < 0.0f,
          "GetStaticObjectPosition(FC) = (%f, %f, %f)", x, y, z);

    AudioObjectType native_mask = AudioObjectType_None;
    CHECK(ISpatialAudioClient_GetNativeStaticObjectTypeMask(sac, &native_mask) == S_OK &&
          (native_mask & (AudioObjectType_FrontLeft | AudioObjectType_FrontRight)) == (AudioObjectType_FrontLeft | AudioObjectType_FrontRight),
          "GetNativeStaticObjectTypeMask (0x%x)", (unsigned)native_mask);

    UINT32 max_dyn = 0;
    CHECK(ISpatialAudioClient_GetMaxDynamicObjectCount(sac, &max_dyn) == S_OK && max_dyn >= 16,
          "GetMaxDynamicObjectCount (%u)", max_dyn);

    CHECK(ISpatialAudioClient_IsSpatialAudioStreamAvailable(sac, &IID_ISpatialAudioObjectRenderStream, NULL) == S_OK,
          "IsSpatialAudioStreamAvailable");

    // Enumerate supported object formats (mono 48 kHz IEEE float).
    IAudioFormatEnumerator *fe = NULL;
    CHECK(ISpatialAudioClient_GetSupportedAudioObjectFormatEnumerator(sac, &fe) == S_OK && fe != NULL,
          "GetSupportedAudioObjectFormatEnumerator");
    if (!fe) return 1;

    UINT32 fmt_count = 0;
    CHECK(IAudioFormatEnumerator_GetCount(fe, &fmt_count) == S_OK && fmt_count >= 1, "GetCount (%u)", fmt_count);
    WAVEFORMATEX *wf = NULL;
    CHECK(IAudioFormatEnumerator_GetFormat(fe, 0, &wf) == S_OK && wf != NULL, "GetFormat(0)");
    if (!wf) return 1;
    CHECK(wf->wFormatTag == WAVE_FORMAT_IEEE_FLOAT && wf->nChannels == 1 && wf->nSamplesPerSec == 48000 && wf->wBitsPerSample == 32,
          "format (tag=%u ch=%u rate=%lu bits=%u)", wf->wFormatTag, wf->nChannels, (unsigned long)wf->nSamplesPerSec, wf->wBitsPerSample);

    CHECK(ISpatialAudioClient_IsAudioObjectFormatSupported(sac, wf) == S_OK, "IsAudioObjectFormatSupported");
    UINT32 max_frames = 0;
    CHECK(ISpatialAudioClient_GetMaxFrameCount(sac, wf, &max_frames) == S_OK && max_frames == 480,
          "GetMaxFrameCount (%u)", max_frames);

    // Release enumerator before activating stream (verify returned WAVEFORMATEX stays valid).
    IAudioFormatEnumerator_Release(fe);

    HANDLE ev = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(ev != NULL, "CreateEventW");

    SpatialAudioObjectRenderStreamActivationParams params;
    memset(&params, 0, sizeof params);
    params.ObjectFormat = wf;
    params.StaticObjectTypeMask = AudioObjectType_FrontLeft | AudioObjectType_FrontRight | AudioObjectType_FrontCenter;
    params.MinDynamicObjectCount = 0;
    params.MaxDynamicObjectCount = 4;
    params.Category = AudioCategory_GameEffects;
    params.EventHandle = ev;
    params.NotifyObject = NULL;

    PROPVARIANT pv;
    memset(&pv, 0, sizeof pv);
    pv.vt = VT_BLOB;
    pv.blob.cbSize = sizeof(params);
    pv.blob.pBlobData = (BYTE *)&params;

    ISpatialAudioObjectRenderStream *stream = NULL;
    hr = ISpatialAudioClient_ActivateSpatialAudioStream(sac, &pv, &IID_ISpatialAudioObjectRenderStream, (void **)&stream);
    CHECK(hr == S_OK && stream != NULL, "ActivateSpatialAudioStream (hr=0x%lx)", (long)hr);
    if (!stream) return 1;

    UINT32 avail_dyn = 0;
    CHECK(ISpatialAudioObjectRenderStream_GetAvailableDynamicObjectCount(stream, &avail_dyn) == S_OK && avail_dyn == 4,
          "GetAvailableDynamicObjectCount (%u)", avail_dyn);

    CHECK(ISpatialAudioObjectRenderStream_Start(stream) == S_OK, "Start");
    // Reset while started must fail with SPTLAUDCLNT_E_STREAM_NOT_STOPPED.
    CHECK(ISpatialAudioObjectRenderStream_Reset(stream) == SPTLAUDCLNT_E_STREAM_NOT_STOPPED,
          "Reset while running returns STREAM_NOT_STOPPED");

    // Run 6 quantum cycles (60 ms), keeping static FL/FR objects alive across cycles just like GTA VI,
    // plus a dynamic object that sets position/volume and ends on cycle 2.
    ISpatialAudioObject *obj_fl = NULL;
    ISpatialAudioObject *obj_fr = NULL;
    ISpatialAudioObject *obj_dyn = NULL;
    for (int cycle = 0; cycle < 6; cycle++) {
        DWORD w = WaitForSingleObject(ev, 500);
        CHECK(w == WAIT_OBJECT_0, "cycle %d WaitForSingleObject (%lu)", cycle, (unsigned long)w);
        if (w != WAIT_OBJECT_0) break;

        UINT32 frames = 0;
        hr = ISpatialAudioObjectRenderStream_BeginUpdatingAudioObjects(stream, &avail_dyn, &frames);
        CHECK(hr == S_OK && frames == 480, "cycle %d BeginUpdatingAudioObjects (hr=0x%lx frames=%u)", cycle, (long)hr, frames);

        if (cycle == 0) {
            CHECK(ISpatialAudioObjectRenderStream_ActivateSpatialAudioObject(stream, AudioObjectType_FrontLeft, &obj_fl) == S_OK && obj_fl,
                  "ActivateSpatialAudioObject(FL)");
            CHECK(ISpatialAudioObjectRenderStream_ActivateSpatialAudioObject(stream, AudioObjectType_FrontRight, &obj_fr) == S_OK && obj_fr,
                  "ActivateSpatialAudioObject(FR)");
            // Duplicate static activation must fail.
            ISpatialAudioObject *dup = NULL;
            CHECK(ISpatialAudioObjectRenderStream_ActivateSpatialAudioObject(stream, AudioObjectType_FrontLeft, &dup) == SPTLAUDCLNT_E_OBJECT_ALREADY_ACTIVE,
                  "duplicate FL returns OBJECT_ALREADY_ACTIVE");
            // Dynamic object.
            CHECK(ISpatialAudioObjectRenderStream_ActivateSpatialAudioObject(stream, AudioObjectType_Dynamic, &obj_dyn) == S_OK && obj_dyn,
                  "ActivateSpatialAudioObject(Dynamic)");
            if (obj_dyn) {
                CHECK(ISpatialAudioObject_SetPosition(obj_dyn, 1.0f, 0.0f, -1.0f) == S_OK, "SetPosition");
                CHECK(ISpatialAudioObject_SetVolume(obj_dyn, 0.0f) == S_OK, "SetVolume");
            }
        }

        // Write a tiny -80 dB pulse on cycle 0 (inaudible on speakers, above the 1e-6
        // audibility gate) and silence on cycles 1..5 to prove end-to-end sample flow
        // through GetBuffer -> EndUpdatingAudioObjects -> AudioRing -> CoreAudio.
        BYTE *buf = NULL;
        UINT32 bytes = 0;
        if (obj_fl) {
            CHECK(ISpatialAudioObject_GetBuffer(obj_fl, &buf, &bytes) == S_OK && buf != NULL && bytes == frames * 4,
                  "cycle %d FL GetBuffer (bytes=%u)", cycle, bytes);
            if (buf) {
                float *f = (float *)buf;
                float v = (cycle == 0) ? 0.0001f : 0.0f;
                for (UINT32 i = 0; i < frames; i++) f[i] = v;
            }
        }
        if (obj_fr) {
            CHECK(ISpatialAudioObject_GetBuffer(obj_fr, &buf, &bytes) == S_OK && buf != NULL && bytes == frames * 4,
                  "cycle %d FR GetBuffer (bytes=%u)", cycle, bytes);
            if (buf) {
                float *f = (float *)buf;
                float v = (cycle == 0) ? -0.0001f : 0.0f;
                for (UINT32 i = 0; i < frames; i++) f[i] = v;
            }
        }
        if (obj_dyn && cycle <= 2) {
            BOOL active = FALSE;
            CHECK(ISpatialAudioObject_IsActive(obj_dyn, &active) == S_OK && active == TRUE, "dyn IsActive cycle %d", cycle);
            CHECK(ISpatialAudioObject_GetBuffer(obj_dyn, &buf, &bytes) == S_OK && buf != NULL && bytes == frames * 4,
                  "cycle %d dyn GetBuffer", cycle);
            if (buf) memset(buf, 0, bytes);
            if (cycle == 2) {
                CHECK(ISpatialAudioObject_SetEndOfStream(obj_dyn, frames) == S_OK, "dyn SetEndOfStream");
            }
        }

        CHECK(ISpatialAudioObjectRenderStream_EndUpdatingAudioObjects(stream) == S_OK, "cycle %d EndUpdatingAudioObjects", cycle);

        if (cycle == 2 && obj_dyn) {
            BOOL active = TRUE;
            CHECK(ISpatialAudioObject_IsActive(obj_dyn, &active) == S_OK && active == FALSE, "dyn inactive after EOS");
            ISpatialAudioObject_Release(obj_dyn);
            obj_dyn = NULL;
        }
    }

    CHECK(ISpatialAudioObjectRenderStream_Stop(stream) == S_OK, "Stop");
    CHECK(ISpatialAudioObjectRenderStream_Reset(stream) == S_OK, "Reset after Stop");
    if (obj_fl) {
        BOOL active = TRUE;
        CHECK(ISpatialAudioObject_IsActive(obj_fl, &active) == S_OK && active == FALSE, "FL inactive after Reset");
        ISpatialAudioObject_Release(obj_fl);
    }
    if (obj_fr) ISpatialAudioObject_Release(obj_fr);
    if (obj_dyn) ISpatialAudioObject_Release(obj_dyn);

    ISpatialAudioObjectRenderStream_Release(stream);
    CloseHandle(ev);
    ISpatialAudioClient_Release(sac);
    IMMDevice_Release(dev);
    IMMDeviceEnumerator_Release(en);

    if (fails) {
        printf("SPATIAL TEST FAILED (%d)\n", fails);
        return 1;
    }
    printf("SPATIAL TEST PASSED\n");
    return 0;
}
