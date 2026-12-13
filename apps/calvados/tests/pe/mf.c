// Calvados check: Media Foundation (MFPlat.DLL and MFReadWrite.dll):
// MFStartup, MFShutdown, MFGetSystemTime, MFCreateAttributes, MFCreateMediaType,
// MFCreateSourceResolver (local-file-only policy), MFCreateSourceReaderFromMediaSource.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <mferror.h>
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL: "); printf(__VA_ARGS__); printf("\n"); } } while (0)

static const GUID KEY_U32  = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0x01}};
static const GUID KEY_U64  = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0x02}};
static const GUID KEY_F64  = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0x03}};
static const GUID KEY_GUID = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0x04}};
static const GUID KEY_STR  = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0x05}};
static const GUID KEY_BLOB = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0x06}};
static const GUID KEY_UNK  = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0x07}};
static const GUID KEY_MISS = {0x11111111, 0x2222, 0x3333, {0x44,0x55,0x66,0x77,0x88,0x99,0xaa,0xff}};

int main(void) {
    CHECK(MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) == S_OK, "MFStartup");

    MFTIME t0 = MFGetSystemTime();
    Sleep(15);
    MFTIME t1 = MFGetSystemTime();
    CHECK(t1 > t0, "MFGetSystemTime monotonic (%lld -> %lld)", (long long)t0, (long long)t1);

    // IMFAttributes property bag across all 7 MF types.
    IMFAttributes *a = NULL;
    CHECK(MFCreateAttributes(&a, 8) == S_OK && a != NULL, "MFCreateAttributes");
    CHECK(IMFAttributes_SetUINT32(a, &KEY_U32, 0xCAFEBABEu) == S_OK, "SetUINT32");
    CHECK(IMFAttributes_SetUINT64(a, &KEY_U64, 0x1122334455667788ULL) == S_OK, "SetUINT64");
    CHECK(IMFAttributes_SetDouble(a, &KEY_F64, 3.25) == S_OK, "SetDouble");
    CHECK(IMFAttributes_SetGUID(a, &KEY_GUID, &MFMediaType_Video) == S_OK, "SetGUID");
    CHECK(IMFAttributes_SetString(a, &KEY_STR, L"calvados") == S_OK, "SetString");
    const UINT8 blob_in[4] = {0xDE, 0xAD, 0xBE, 0xEF};
    CHECK(IMFAttributes_SetBlob(a, &KEY_BLOB, blob_in, sizeof blob_in) == S_OK, "SetBlob");

    IMFAttributes *child = NULL;
    CHECK(MFCreateAttributes(&child, 1) == S_OK && child != NULL, "child attributes");
    CHECK(IMFAttributes_SetUnknown(a, &KEY_UNK, (IUnknown *)child) == S_OK, "SetUnknown");
    IMFAttributes_Release(child);

    UINT32 u32 = 0; UINT64 u64 = 0; double f64 = 0.0; GUID g = {0};
    CHECK(IMFAttributes_GetUINT32(a, &KEY_U32, &u32) == S_OK && u32 == 0xCAFEBABEu, "GetUINT32");
    CHECK(IMFAttributes_GetUINT64(a, &KEY_U64, &u64) == S_OK && u64 == 0x1122334455667788ULL, "GetUINT64");
    CHECK(IMFAttributes_GetDouble(a, &KEY_F64, &f64) == S_OK && f64 == 3.25, "GetDouble");
    CHECK(IMFAttributes_GetGUID(a, &KEY_GUID, &g) == S_OK && memcmp(&g, &MFMediaType_Video, sizeof g) == 0, "GetGUID");

    UINT32 slen = 0; WCHAR sbuf[32] = {0}; LPWSTR salloc = NULL;
    CHECK(IMFAttributes_GetStringLength(a, &KEY_STR, &slen) == S_OK && slen == 8, "GetStringLength (%u)", slen);
    CHECK(IMFAttributes_GetString(a, &KEY_STR, sbuf, 32, &slen) == S_OK && wcscmp(sbuf, L"calvados") == 0, "GetString");
    CHECK(IMFAttributes_GetAllocatedString(a, &KEY_STR, &salloc, &slen) == S_OK && salloc && wcscmp(salloc, L"calvados") == 0, "GetAllocatedString");
    CoTaskMemFree(salloc);

    UINT32 bsz = 0; UINT8 bbuf[8] = {0}; UINT8 *balloc = NULL;
    CHECK(IMFAttributes_GetBlobSize(a, &KEY_BLOB, &bsz) == S_OK && bsz == 4, "GetBlobSize (%u)", bsz);
    CHECK(IMFAttributes_GetBlob(a, &KEY_BLOB, bbuf, sizeof bbuf, &bsz) == S_OK && memcmp(bbuf, blob_in, 4) == 0, "GetBlob");
    CHECK(IMFAttributes_GetAllocatedBlob(a, &KEY_BLOB, &balloc, &bsz) == S_OK && balloc && bsz == 4 && memcmp(balloc, blob_in, 4) == 0, "GetAllocatedBlob");
    CoTaskMemFree(balloc);

    IMFAttributes *got_child = NULL;
    CHECK(IMFAttributes_GetUnknown(a, &KEY_UNK, &IID_IMFAttributes, (void **)&got_child) == S_OK && got_child != NULL, "GetUnknown");
    if (got_child) IMFAttributes_Release(got_child);

    // Missing & wrong-type errors.
    CHECK(IMFAttributes_GetUINT32(a, &KEY_MISS, &u32) == MF_E_ATTRIBUTENOTFOUND, "missing attr");
    CHECK(IMFAttributes_GetUINT32(a, &KEY_STR, &u32) == MF_E_INVALIDTYPE, "wrong attr type");

    // GetItem + PropVariantClear + CopyAllItems + Compare.
    PROPVARIANT pv;
    memset(&pv, 0, sizeof pv);
    CHECK(IMFAttributes_GetItem(a, &KEY_STR, &pv) == S_OK && pv.vt == VT_LPWSTR && wcscmp(pv.pwszVal, L"calvados") == 0, "GetItem string");
    CHECK(PropVariantClear(&pv) == S_OK, "PropVariantClear string");

    IMFAttributes *b = NULL;
    CHECK(MFCreateAttributes(&b, 8) == S_OK && IMFAttributes_CopyAllItems(a, b) == S_OK, "CopyAllItems");
    BOOL eq = FALSE;
    CHECK(IMFAttributes_Compare(a, b, MF_ATTRIBUTES_MATCH_ALL_ITEMS, &eq) == S_OK && eq == TRUE, "Compare equal");
    CHECK(IMFAttributes_DeleteItem(b, &KEY_U32) == S_OK, "DeleteItem");
    CHECK(IMFAttributes_Compare(a, b, MF_ATTRIBUTES_MATCH_ALL_ITEMS, &eq) == S_OK && eq == FALSE, "Compare after DeleteItem");
    IMFAttributes_Release(b);
    IMFAttributes_Release(a);

    // IMFMediaType.
    IMFMediaType *mt1 = NULL, *mt2 = NULL;
    CHECK(MFCreateMediaType(&mt1) == S_OK && MFCreateMediaType(&mt2) == S_OK, "MFCreateMediaType");
    CHECK(IMFMediaType_SetGUID(mt1, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio) == S_OK, "SetGUID major");
    CHECK(IMFMediaType_SetGUID(mt1, &MF_MT_SUBTYPE, &MFAudioFormat_Float) == S_OK, "SetGUID subtype");
    CHECK(IMFMediaType_CopyAllItems(mt1, (IMFAttributes *)mt2) == S_OK, "MediaType CopyAllItems");
    GUID major = {0};
    CHECK(IMFMediaType_GetMajorType(mt1, &major) == S_OK && memcmp(&major, &MFMediaType_Audio, sizeof major) == 0, "GetMajorType");
    DWORD eq_flags = 0;
    CHECK(IMFMediaType_IsEqual(mt1, mt2, &eq_flags) == S_OK && (eq_flags & MF_MEDIATYPE_EQUAL_MAJOR_TYPES), "IsEqual matching (0x%lx)", (unsigned long)eq_flags);
    IMFMediaType_Release(mt2);

    // IMFSourceResolver + IMFSourceReader.
    IMFSourceResolver *res = NULL;
    CHECK(MFCreateSourceResolver(&res) == S_OK && res != NULL, "MFCreateSourceResolver");
    MF_OBJECT_TYPE otype = MF_OBJECT_INVALID;
    IUnknown *unk_src = NULL;
    CHECK(IMFSourceResolver_CreateObjectFromURL(res, L"http://example.com/movie.mp4", MF_RESOLUTION_MEDIASOURCE, NULL, &otype, &unk_src) == MF_E_UNSUPPORTED_SCHEME,
          "http URL refused");

    // Local file via CreateObjectFromURL -> IMFMediaSource -> IMFSourceReader.
    HANDLE f = CreateFileW(L"mf_test_dummy.bin", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    CHECK(f != INVALID_HANDLE_VALUE, "create temp media file");
    DWORD written = 0;
    WriteFile(f, "DATA", 4, &written, NULL);
    CloseHandle(f);

    CHECK(IMFSourceResolver_CreateObjectFromURL(res, L"mf_test_dummy.bin", MF_RESOLUTION_MEDIASOURCE, NULL, &otype, &unk_src) == S_OK
          && otype == MF_OBJECT_MEDIASOURCE && unk_src != NULL, "resolve local file");
    IMFMediaSource *ms = NULL;
    CHECK(IUnknown_QueryInterface(unk_src, &IID_IMFMediaSource, (void **)&ms) == S_OK && ms != NULL, "QI IMFMediaSource");
    IUnknown_Release(unk_src);

    IMFSourceReader *rdr = NULL;
    CHECK(MFCreateSourceReaderFromMediaSource(ms, NULL, &rdr) == S_OK && rdr != NULL, "MFCreateSourceReaderFromMediaSource");
    BOOL sel = FALSE;
    CHECK(IMFSourceReader_GetStreamSelection(rdr, 0, &sel) == S_OK && sel == TRUE, "GetStreamSelection(0)");
    CHECK(IMFSourceReader_SetCurrentMediaType(rdr, 0, NULL, mt1) == S_OK, "SetCurrentMediaType");
    IMFMediaType *cur = NULL;
    CHECK(IMFSourceReader_GetCurrentMediaType(rdr, 0, &cur) == S_OK && cur != NULL, "GetCurrentMediaType");
    IMFMediaType_Release(cur);

    DWORD actual = 99, sflags = 0;
    LONGLONG ts = -1;
    IMFSample *sample = (IMFSample *)0x1;
    CHECK(IMFSourceReader_ReadSample(rdr, MF_SOURCE_READER_FIRST_AUDIO_STREAM, 0, &actual, &sflags, &ts, &sample) == S_OK
          && (sflags & MF_SOURCE_READERF_ENDOFSTREAM) && sample == NULL, "ReadSample EOF");

    IMFSourceReader_Release(rdr);
    IMFMediaSource_Shutdown(ms);
    IMFMediaSource_Release(ms);
    IMFSourceResolver_Release(res);
    IMFMediaType_Release(mt1);
    DeleteFileW(L"mf_test_dummy.bin");

    CHECK(MFShutdown() == S_OK, "MFShutdown");

    if (fails) {
        printf("MF TEST FAILED (%d)\n", fails);
        return 1;
    }
    printf("MF TEST PASSED\n");
    return 0;
}
