// Compiles one HLSL file with DXC from D3DMetal's libdxcompiler.dylib (no dxc binary on macOS), with
// larp's flags for replacement shaders (apps/larp/build.rs): -T <profile> -E main -HV 2021 -O3
// -Qstrip_reflect, includes resolved beside the source.
//   clang -arch x86_64 -o dxc_compile dxc_compile.c -ldl
//   dxc_compile <libdxcompiler.dylib> <src.hlsl> <profile> <out.dxil>
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } GUID;
static const GUID CLSID_DxcCompiler = {0x73e22d93, 0xe6ce, 0x47f3, {0xb5, 0xbf, 0xf0, 0x66, 0x4f, 0x39, 0xc1, 0xb0}};
static const GUID IID_IDxcCompiler3 = {0x228b4687, 0x5a6a, 0x4730, {0x90, 0x0c, 0x97, 0x02, 0xb2, 0x20, 0x3f, 0x54}};
static const GUID CLSID_DxcUtils = {0x6245d6af, 0x66e0, 0x48fd, {0x80, 0xb4, 0x4d, 0x27, 0x17, 0x96, 0x74, 0x8c}};
static const GUID IID_IDxcUtils = {0x4605c4cb, 0x2019, 0x492a, {0xad, 0xa4, 0x65, 0xf2, 0x0b, 0xb7, 0xd6, 0x7f}};
static const GUID IID_IDxcResult = {0x58346cda, 0xdde7, 0x4497, {0x94, 0x61, 0x6f, 0x87, 0xaf, 0x5e, 0x06, 0x59}};
typedef struct { const void *ptr; size_t size; uint32_t encoding; } DxcBuffer;
typedef long (*create_fn)(const GUID *, const GUID *, void **);
static void *slot(void *o, int i) { return (*(void ***)o)[i]; }
int main(int argc, char **argv) {
    if (argc < 5) { fprintf(stderr, "usage: dxc_compile <libdxcompiler.dylib> <src> <profile> <out> [extra dxc args...]\n"); return 2; }
    void *lib = dlopen(argv[1], RTLD_NOW);
    if (!lib) { printf("%s\n", dlerror()); return 2; }
    create_fn create = (create_fn)dlsym(lib, "DxcCreateInstance");
    void *utils = 0, *compiler = 0;
    if (create(&CLSID_DxcUtils, &IID_IDxcUtils, &utils) < 0 || create(&CLSID_DxcCompiler, &IID_IDxcCompiler3, &compiler) < 0) { printf("no DXC objects\n"); return 2; }
    FILE *f = fopen(argv[2], "rb"); if (!f) { perror(argv[2]); return 2; }
    fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
    char *src = malloc(n); fread(src, 1, n, f); fclose(f);
    void *include = 0;
    long (*default_include)(void *, void **) = slot(utils, 9);
    default_include(utils, &include);
    wchar_t wsrc[1024], wprof[32];
    mbstowcs(wsrc, argv[2], 1024); mbstowcs(wprof, argv[3], 32);
    const wchar_t *args[32];
    uint32_t nargs = 0;
    args[nargs++] = wsrc;
    args[nargs++] = L"-T"; args[nargs++] = wprof;
    args[nargs++] = L"-E"; args[nargs++] = L"main";
    args[nargs++] = L"-HV"; args[nargs++] = L"2021";
    args[nargs++] = L"-O3";
    args[nargs++] = L"-Qstrip_reflect";
    if (getenv("DXC_16BIT")) args[nargs++] = L"-enable-16bit-types";
    wchar_t wextra[16][256];
    for (int i = 5; i < argc && i - 5 < 16 && nargs < 32; i++) {
        mbstowcs(wextra[i - 5], argv[i], 256);
        args[nargs++] = wextra[i - 5];
    }
    DxcBuffer buf = {src, (size_t)n, 0};
    void *result = 0;
    long (*compile)(void *, const DxcBuffer *, const wchar_t **, uint32_t, void *, const GUID *, void **) = slot(compiler, 3);
    long hr = compile(compiler, &buf, args, nargs, include, &IID_IDxcResult, &result);
    if (hr < 0 || !result) { printf("compile call failed 0x%lx\n", hr & 0xffffffff); return 1; }
    long status = 0;
    ((long (*)(void *, long *))slot(result, 3))(result, &status);
    void *errors = 0;
    ((long (*)(void *, void **))slot(result, 5))(result, &errors);
    if (errors) {
        size_t es = ((size_t (*)(void *))slot(errors, 4))(errors);
        if (es > 1) printf("%.*s\n", (int)es, (char *)((void *(*)(void *))slot(errors, 3))(errors));
    }
    if (status < 0) { printf("COMPILE FAILED 0x%lx\n", status & 0xffffffff); return 1; }
    void *blob = 0;
    ((long (*)(void *, void **))slot(result, 4))(result, &blob);
    size_t size = ((size_t (*)(void *))slot(blob, 4))(blob);
    f = fopen(argv[4], "wb"); fwrite(((void *(*)(void *))slot(blob, 3))(blob), 1, size, f); fclose(f);
    printf("COMPILED %zu bytes\n", size);
    return 0;
}
