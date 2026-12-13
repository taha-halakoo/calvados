// Calvados check: the XSystem, XGame, and XSpeechSynthesizer game runtime
// areas (xgameruntime.dll QueryApiImpl) and the OEM ConsoleMode registry key
// titles read for XSystemGetDeviceType.
#include <windows.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>

static int failed;
#define CHECK(c, what) do { \
    int _ok = (c); \
    printf("  %s %s\n", _ok ? "ok  " : "FAIL", what); \
    if (!_ok) failed++; \
} while (0)

typedef HRESULT (*init_ex2_fn)(unsigned long long version, unsigned long long build, unsigned long long flags, const void *options);
typedef HRESULT (*query_api_fn)(const GUID *provider, const GUID *iid, void **out);
typedef unsigned (*release_fn)(void *self);

// XSystem (console id, sandbox id, device id, analytics, registry ConsoleMode).
static const GUID XSYSTEM_PROVIDER = {0xe349bd1a, 0xfc20, 0x4e40, {0xb9, 0x9c, 0x41, 0x78, 0xcc, 0x6b, 0x40, 0x9f}};
static const GUID XSYSTEM_IID      = {0x6fd71f09, 0x7513, 0x49f0, {0x89, 0xbc, 0xbf, 0xaf, 0x5d, 0xf6, 0xf8, 0x52}};
static const GUID XSYSTEM_IID_2026 = {0x1861cf2e, 0xe18b, 0x4834, {0xa9, 0xf5, 0xb4, 0xa4, 0xe6, 0xef, 0xb4, 0xcf}};
static const GUID ANALYTICS_GUID   = {0xb884675d, 0xb738, 0x4a9c, {0x81, 0x5d, 0x9a, 0x9a, 0x1e, 0x0c, 0x6c, 0x9b}};

typedef HRESULT (*sys_str_fn)(void *self, size_t size, char *buffer, size_t *used);

typedef struct {
    unsigned short major, minor, build, revision;
} xversion_t;

typedef struct {
    xversion_t os;
    xversion_t hosting_os;
    char family[64];
    char form[64];
} analytics_info_t;

// COM method returning a large struct in MSVC x64 ABI: (this, out_ptr) -> out_ptr.
typedef analytics_info_t *(*analytics_info_fn)(void *self, analytics_info_t *out);

// XGame (title id, features, invites, events).
static const GUID XGAME_TITLE_PROVIDER = {0x973a344e, 0x24bf, 0x4d0f, {0x84, 0x57, 0x56, 0xc5, 0x34, 0x89, 0x2b, 0x29}};
static const GUID XGAME_TITLE_IID      = {0x2549f142, 0x6419, 0x4a06, {0x97, 0xb5, 0x93, 0x1a, 0xab, 0x7c, 0x2f, 0x34}};
static const GUID XGAME_FEATURES       = {0x8836fe87, 0xedb9, 0x4fe3, {0x8d, 0xad, 0x05, 0xf0, 0xd2, 0xcd, 0x5b, 0x40}};
static const GUID XGAME_INVITES        = {0x0651aae2, 0x4012, 0x4077, {0xbf, 0x84, 0x8b, 0x90, 0x97, 0x09, 0x0e, 0x2c}};
static const GUID XGAME_EVENTS         = {0xbbfbdcc7, 0xbfe7, 0x409b, {0xa5, 0xca, 0xed, 0xf0, 0x54, 0x96, 0x0b, 0x4d}};

typedef HRESULT (*title_id_fn)(void *self, unsigned *out);
typedef bool (*feature_fn)(void *self, unsigned feature);
typedef HRESULT (*invite_reg_fn)(void *self, const void *queue, void *ctx, const void *cb, unsigned long long *token);
typedef bool (*invite_unreg_fn)(void *self, unsigned long long token, bool wait);
typedef HRESULT (*event_write_fn)(void *self, const void *user, const char *scid, const char *session, const char *name, const char *dims, const char *meas);

// XSpeechSynthesizer (accessibility).
static const GUID SPEECH_PROVIDER = {0x3e241977, 0x6237, 0x41e9, {0x85, 0x59, 0x10, 0x2c, 0x2d, 0x99, 0x83, 0xf1}};
static const GUID SAVE_PROVIDER = {0x704c3f58, 0xe629, 0x4cc2, {0xb1, 0x97, 0x30, 0x51, 0x1b, 0x99, 0x6f, 0xe2}};
static const GUID SAVE_IID_2026 = {0x1bfff3af, 0xf14a, 0x40a3, {0x8e, 0x35, 0x9a, 0xda, 0x90, 0x65, 0x93, 0xf9}};
static const GUID SPEECH_IID      = {0xd722b373, 0x8c4d, 0x4692, {0x9e, 0x51, 0xd6, 0xad, 0x9b, 0x37, 0xaa, 0x7d}};

typedef HRESULT (*speech_enum_fn)(void *self, void *ctx, const void *cb);
typedef HRESULT (*speech_create_fn)(void *self, void **out);
typedef HRESULT (*speech_close_fn)(void *self, void *handle);
typedef HRESULT (*speech_default_voice_fn)(void *self, void *synth);
typedef HRESULT (*speech_custom_voice_fn)(void *self, void *synth, const char *voice);
typedef HRESULT (*speech_stream_fn)(void *self, void *synth, const char *text, void **out);
typedef HRESULT (*speech_size_fn)(void *self, void *stream, size_t *out);
typedef HRESULT (*speech_data_fn)(void *self, void *stream, size_t size, unsigned char *buf, size_t *used);

int main(void) {
    printf("Calvados game runtime (XSystem, XGame, XSpeechSynthesizer) test\n");

    FILE *cfg = fopen("MicrosoftGame.Config", "wb");
    if (cfg) {
        fputs("<Game><TitleId>4D530AA4</TitleId></Game>\n", cfg);
        fclose(cfg);
    }

    HMODULE rt = LoadLibraryExW(L"xgameruntime.dll", 0, 0);
    CHECK(rt != 0, "LoadLibraryExW(xgameruntime.dll)");
    init_ex2_fn init_ex2 = (init_ex2_fn)(void *)GetProcAddress(rt, "InitializeApiImplEx2");
    query_api_fn query = (query_api_fn)(void *)GetProcAddress(rt, "QueryApiImpl");
    CHECK(init_ex2 && query && init_ex2(0, 0, 0, 0) == S_OK, "InitializeApiImplEx2 + QueryApiImpl");
    if (!query) {
        DeleteFileW(L"MicrosoftGame.Config");
        printf("RUNTIME TEST FAILED\n");
        return 1;
    }

    // 1. XSystem (both 2026 and older IIDs).
    void *sys = 0, *sys_old = 0;
    CHECK(query(&XSYSTEM_PROVIDER, &XSYSTEM_IID_2026, &sys) == S_OK && sys, "QueryApiImpl XSystem (2026 IID)");
    CHECK(query(&XSYSTEM_PROVIDER, &XSYSTEM_IID, &sys_old) == S_OK && sys_old == sys, "QueryApiImpl XSystem (2022 IID)");
    if (sys) {
        void **vt = *(void ***)sys;
        char cid[64] = {0}, sbx[32] = {0}, did[64] = {0};
        size_t used = 0;
        CHECK(((sys_str_fn)vt[3])(sys, 10, cid, &used) == (HRESULT)0x8007007A, "XSystemGetConsoleId rejects small buffer");
        CHECK(((sys_str_fn)vt[3])(sys, sizeof cid, cid, &used) == S_OK && used == 39 && strlen(cid) == 38, "XSystemGetConsoleId (38 chars + NUL)");
        CHECK(((sys_str_fn)vt[4])(sys, sizeof sbx, sbx, &used) == S_OK && used == 7 && !strcmp(sbx, "RETAIL"), "XSystemGetXboxLiveSandboxId == RETAIL");
        CHECK(((sys_str_fn)vt[5])(sys, sizeof did, did, &used) == S_OK && used == 45 && strlen(did) == 44, "XSystemGetAppSpecificDeviceId (44 chars + NUL)");
        CHECK(((release_fn)vt[2])(sys) == 1, "XSystem Release");
    }

    // 2. XSystem analytics (b884675d-b738-4a9c-815d-9a9a1e0c6c9b).
    void *ana = 0;
    CHECK(query(&ANALYTICS_GUID, &ANALYTICS_GUID, &ana) == S_OK && ana, "QueryApiImpl XSystem analytics");
    if (ana) {
        void **vt = *(void ***)ana;
        analytics_info_t info;
        memset(&info, 0xcc, sizeof info);
        analytics_info_t *ret = ((analytics_info_fn)vt[3])(ana, &info);
        CHECK(ret == &info && info.os.major == 10 && info.os.build == 22000 && info.hosting_os.major == 10,
              "XSystemGetAnalyticsInfo OS version 10.0.22000.0");
        CHECK(!strcmp(info.family, "Xbox") && !strcmp(info.form, "Xbox Series X"),
              "XSystemGetAnalyticsInfo family=Xbox, form=Xbox Series X");
    }

    // 3. XSystem device type via OEM ConsoleMode registry value.
    HKEY key = 0, other = (HKEY)(ULONG_PTR)0xdead;
    LONG rc = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"Software\\Microsoft\\Windows NT\\CurrentVersion\\OEM", 0, KEY_READ, &key);
    CHECK(rc == ERROR_SUCCESS && key != 0, "RegOpenKeyExW OEM key");
    if (key) {
        DWORD kind = 0, mode = 0, sz = 2;
        CHECK(RegQueryValueExW(key, L"ConsoleMode", 0, &kind, (BYTE *)&mode, &sz) == ERROR_MORE_DATA && sz == 4 && kind == REG_DWORD,
              "RegQueryValueExW ConsoleMode short buffer -> ERROR_MORE_DATA (4 bytes, REG_DWORD)");
        sz = sizeof mode;
        CHECK(RegQueryValueExW(key, L"ConsoleMode", 0, &kind, (BYTE *)&mode, &sz) == ERROR_SUCCESS && mode == 0x64 && sz == 4,
              "RegQueryValueExW ConsoleMode == 0x64 (Xbox Series X)");
        CHECK(RegQueryValueExW(key, L"NoSuchValue", 0, 0, 0, 0) == ERROR_FILE_NOT_FOUND,
              "RegQueryValueExW unknown value -> ERROR_FILE_NOT_FOUND");
        HKEY sub = 0;
        CHECK(RegOpenKeyW(key, L"Sub", &sub) == ERROR_FILE_NOT_FOUND, "OEM key has no subkeys");
        CHECK(RegCloseKey(key) == ERROR_SUCCESS, "RegCloseKey OEM key");
    }
    CHECK(RegOpenKeyW(HKEY_LOCAL_MACHINE, L"Software\\DoesNotExist", &other) == ERROR_FILE_NOT_FOUND && other == 0,
          "RegOpenKeyW non-OEM key -> ERROR_FILE_NOT_FOUND");

    // 4. XGame (title id, features, invites, events).
    void *title_obj = 0, *feat_obj = 0, *inv_obj = 0, *ev_obj = 0;
    CHECK(query(&XGAME_TITLE_PROVIDER, &XGAME_TITLE_IID, &title_obj) == S_OK && title_obj, "QueryApiImpl XGame title");
    if (title_obj) {
        void **vt = *(void ***)title_obj;
        unsigned tid = 0;
        CHECK(((title_id_fn)vt[3])(title_obj, &tid) == S_OK && tid == 0x4D530AA4u,
              "XGameGetXboxTitleId reads TitleId from MicrosoftGame.Config");
    }
    DeleteFileW(L"MicrosoftGame.Config");

    CHECK(query(&XGAME_FEATURES, &XGAME_FEATURES, &feat_obj) == S_OK && feat_obj, "QueryApiImpl XGame features");
    if (feat_obj) {
        void **vt = *(void ***)feat_obj;
        feature_fn avail = (feature_fn)vt[3];
        CHECK(avail(feat_obj, 5) && avail(feat_obj, 13) && avail(feat_obj, 15) && !avail(feat_obj, 17) && !avail(feat_obj, 21),
              "XGameIsFeatureAvailable (Game/Speech/System true, Threads/Streaming false)");
    }

    CHECK(query(&XGAME_INVITES, &XGAME_INVITES, &inv_obj) == S_OK && inv_obj, "QueryApiImpl XGameInvite");
    if (inv_obj) {
        void **vt = *(void ***)inv_obj;
        unsigned long long tok = 0;
        CHECK(((invite_reg_fn)vt[3])(inv_obj, 0, 0, 0, &tok) == S_OK && tok != 0, "XGameInviteRegisterForEvent");
        CHECK(((invite_unreg_fn)vt[4])(inv_obj, tok, true), "XGameInviteUnregisterForEvent");
    }

    CHECK(query(&XGAME_EVENTS, &XGAME_EVENTS, &ev_obj) == S_OK && ev_obj, "QueryApiImpl XGameEvent");
    if (ev_obj) {
        void **vt = *(void ***)ev_obj;
        CHECK(((event_write_fn)vt[3])(ev_obj, 0, "00000000-0000-0000-0000-00004d530aa4", "sess", "BootFinished", "{}", "{}") == S_OK,
              "XGameEventWrite");
    }

    // XGameSave, as GTA VI asks for it (the provider with its 2026 interface id).
    void *save = 0, *save_old = 0;
    CHECK(query(&SAVE_PROVIDER, &SAVE_IID_2026, &save) == S_OK && save, "QueryApiImpl XGameSave (2026 IID)");
    CHECK(query(&SAVE_PROVIDER, &SAVE_PROVIDER, &save_old) == S_OK && save_old == save, "QueryApiImpl XGameSave (provider id)");

    // 5. XSpeechSynthesizer.
    void *sp = 0;
    CHECK(query(&SPEECH_PROVIDER, &SPEECH_IID, &sp) == S_OK && sp, "QueryApiImpl XSpeechSynthesizer");
    if (sp) {
        void **vt = *(void ***)sp;
        void *synth = 0, *stream = 0, *ssml_stream = 0;
        size_t sz = 0, used = 0;
        unsigned char wav[64] = {0};
        CHECK(((speech_enum_fn)vt[8])(sp, 0, 0) == S_OK, "XSpeechSynthesizerEnumerateInstalledVoices");
        CHECK(((speech_create_fn)vt[9])(sp, &synth) == S_OK && synth != 0, "XSpeechSynthesizerCreate");
        CHECK(((speech_default_voice_fn)vt[11])(sp, synth) == S_OK &&
              ((speech_custom_voice_fn)vt[12])(sp, synth, "en-US") == S_OK,
              "XSpeechSynthesizerSetDefaultVoice / SetCustomVoice");
        CHECK(((speech_stream_fn)vt[13])(sp, synth, "hello", &stream) == S_OK && stream != 0 &&
              ((speech_stream_fn)vt[21])(sp, synth, "<speak>hi</speak>", &ssml_stream) == S_OK && ssml_stream != 0,
              "XSpeechSynthesizerCreateStreamFromText / FromSsml");
        CHECK(((speech_size_fn)vt[15])(sp, stream, &sz) == S_OK && sz == 44, "XSpeechSynthesizerGetStreamDataSize == 44");
        CHECK(((speech_data_fn)vt[16])(sp, stream, 16, wav, &used) == (HRESULT)0x8007007A,
              "XSpeechSynthesizerGetStreamData rejects small buffer");
        CHECK(((speech_data_fn)vt[16])(sp, stream, sizeof wav, wav, &used) == S_OK && used == 44 &&
              !memcmp(wav, "RIFF", 4) && !memcmp(wav + 8, "WAVEfmt ", 8) && !memcmp(wav + 36, "data\0\0\0\0", 8),
              "XSpeechSynthesizerGetStreamData returns valid silent WAVE");
        CHECK(((speech_close_fn)vt[14])(sp, stream) == S_OK && ((speech_close_fn)vt[10])(sp, synth) == S_OK,
              "XSpeechSynthesizerCloseStreamHandle / CloseHandle");
    }

    printf(failed ? "RUNTIME TEST FAILED (%d)\n" : "RUNTIME TEST PASSED\n", failed);
    return failed != 0;
}
