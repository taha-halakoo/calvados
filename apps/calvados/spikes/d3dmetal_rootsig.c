// D3DMetal's D3D12SerializeRootSignature with and without an error-blob pointer, as larp-gpu
// (`host.rs` root_signature_from_params passes none) and the convert check (passes one) call it.
// Build: clang -arch x86_64 -o r d3dmetal_rootsig.c; run: arch -x86_64 ./r <...>/D3DMetal.framework
#include <dlfcn.h>
#include <stdio.h>
#include <stdint.h>
#define MS __attribute__((ms_abi))
typedef long (MS *serialize_fn)(const void *, int, void **, void **);
typedef struct { int type; uint32_t a, b, c; int vis; } Param; // D3D12_ROOT_PARAMETER: type, union(12), visibility
typedef struct { uint32_t n; uint32_t pad; const void *params; uint32_t nsamp; uint32_t pad2; const void *samp; int flags; } Desc;
static size_t size_of(void *blob) { if (!blob) return 0; void **vt = *(void ***)blob; return ((size_t (MS *)(void *))vt[4])(blob); }
int main(int argc, char **argv) {
    char lib[2048];
    snprintf(lib, sizeof lib, "%s/D3DMetal", argv[1]);
    setvbuf(stdout, 0, _IONBF, 0);
    void *h = dlopen(lib, RTLD_NOW | RTLD_LOCAL);
    if (!h) { printf("dlopen: %s\n", dlerror()); return 2; }
    serialize_fn ser = (serialize_fn)dlsym(h, "D3D12SerializeRootSignature");
    // 4 x 32-bit constants at b0, an SRV at t0, a UAV at u0 (types 1, 3, 4).
    // D3D12_ROOT_PARAMETER: type, 4 bytes of padding, a 16-byte union, visibility, padding.
    struct { int type; int pad; uint32_t u[4]; int vis; int pad2; } p[3] = {
        {1, 0, {0, 0, 4, 0}, 0, 0}, {3, 0, {0, 0, 0, 0}, 0, 0}, {4, 0, {0, 0, 0, 0}, 0, 0}};
    Desc d = {3, 0, p, 0, 0, 0, 0};
    if (!ser) { printf("no D3D12SerializeRootSignature\n"); return 2; }
    void *blob = 0, *err = 0;
    long hr;
    if (argc > 2) {
        hr = ser(&d, 1, &blob, &err);
        printf("an error pointer first: hr=0x%08lx blob=%p (%zu bytes) err=%p\n", hr & 0xffffffff, blob, size_of(blob), err);
        blob = 0;
    }
    printf("calling with no error pointer...\n");
    hr = ser(&d, 1, &blob, 0);
    printf("no error pointer: hr=0x%08lx blob=%p (%zu bytes)\n", hr & 0xffffffff, blob, size_of(blob));
    blob = 0;
    hr = ser(&d, 1, &blob, &err);
    printf("an error pointer: hr=0x%08lx blob=%p (%zu bytes) err=%p\n", hr & 0xffffffff, blob, size_of(blob), err);
    return 0;
}
