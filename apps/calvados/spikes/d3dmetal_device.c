// Spike: D3DMetal's D3D12 in a plain macOS process (no Wine), native vtables (SysV ABI).
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <dlfcn.h>
typedef struct { uint32_t d1; uint16_t d2, d3; uint8_t d4[8]; } GUID;
typedef long HRESULT;
typedef void **Obj;               // COM object: first word is the vtable
#define VT(o) (*(void ***)(o))
#define MS __attribute__((ms_abi))
int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    const char *path = argv[1];
    void *h = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    printf("dlopen D3DMetal: %s\n", h ? "ok" : dlerror());
    if (!h) return 1;
    printf("calling D3D12CreateDevice...\n");
    HRESULT (MS *create)(void *, uint32_t, const GUID *, void **) = dlsym(h, "D3D12CreateDevice");
    const GUID *iid_dev = dlsym(h, "IID_ID3D12Device"), *iid_q = dlsym(h, "IID_ID3D12CommandQueue");
    printf("D3D12CreateDevice at %p, IID_ID3D12Device at %p\n", (void *)create, (void *)iid_dev);
    void *dev = NULL;
    HRESULT hr = create(NULL, 0xc000 /* FL 12_0 */, iid_dev, &dev);
    printf("D3D12CreateDevice: hr=0x%08lx device=%p\n", (unsigned long)hr & 0xffffffff, dev);
    if (hr < 0 || !dev) return 2;
    uint32_t (MS *nodes)(void *) = VT(dev)[7];
    printf("GetNodeCount (vtable slot 7): %u\n", nodes(dev));
    struct { uint32_t msps, enhanced, relaxed; } o12 = {0};
    HRESULT (MS *check)(void *, uint32_t, void *, uint32_t) = VT(dev)[13];
    hr = check(dev, 41 /* D3D12_FEATURE_D3D12_OPTIONS12 */, &o12, sizeof o12);
    printf("CheckFeatureSupport(OPTIONS12): hr=0x%08lx EnhancedBarriers=%u\n", (unsigned long)hr & 0xffffffff, o12.enhanced);
    struct { uint32_t type; int32_t prio; uint32_t flags, node; } qd = {0, 0, 0, 0};
    void *q = NULL;
    HRESULT (MS *mkq)(void *, const void *, const GUID *, void **) = VT(dev)[8];
    hr = mkq(dev, &qd, iid_q, &q);
    printf("CreateCommandQueue (slot 8): hr=0x%08lx queue=%p\n", (unsigned long)hr & 0xffffffff, q);
    printf("%s\n", (hr >= 0 && q) ? "SPIKE: D3DMetal D3D12 works in-process without Wine" : "SPIKE: failed");
    return 0;
}
