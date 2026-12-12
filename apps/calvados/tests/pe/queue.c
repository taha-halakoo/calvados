// Calvados check: GTA VI's own sequence after device creation (title+0x2478440):
// GetCustomHeapProperties x3, then CreateCommandQueue.
#include <windows.h>
#include <stdio.h>
__declspec(dllimport) long D3D12XboxCreateDevice(void *adapter, const void *params, const GUID *iid, void **device);
static const GUID DEVICE_IID = {0x5405c344, 0xd457, 0x444e, {0xb4, 0xdd, 0x23, 0x66, 0xe4, 0x5a, 0xee, 0x39}};
static const GUID QUEUE_IID = {0x0ec870a6, 0x5d7e, 0x4c22, {0x8c, 0xfc, 0x5b, 0xaa, 0xe0, 0x76, 0x16, 0xed}};
typedef void (*heap_props_fn)(void *result, void *device, unsigned node, unsigned type);
typedef long (*queue_fn)(void *device, const unsigned *desc, const GUID *iid, void **out);
int main(void) {
    CreateWindowExA(0, "GTA", "Americas", WS_OVERLAPPEDWINDOW, 0, 0, 3840, 2160, 0, 0, 0, 0);
    unsigned params[16] = {0x20004, 0, 0x100000};
    params[10] = 1; params[15] = 0x20;
    void *dev = 0;
    long hr = D3D12XboxCreateDevice(0, params, &DEVICE_IID, &dev);
    printf("D3D12XboxCreateDevice hr=%08lx device=%p\n", hr, dev);
    if (hr < 0) return 1;
    void **vt = *(void ***)dev;
    unsigned props[8];
    for (unsigned t = 1; t <= 3; t++) {
        memset(props, 0xcc, sizeof props);
        ((heap_props_fn)vt[26])(props, dev, 1, t);
        printf("GetCustomHeapProperties(%u): %u %u %u %u %u\n", t, props[0], props[1], props[2], props[3], props[4]);
    }
    unsigned desc[4] = {0, 0, 0, 1};
    void *queue = 0;
    hr = ((queue_fn)vt[8])(dev, desc, &QUEUE_IID, &queue);
    printf("CreateCommandQueue hr=%08lx queue=%p\n", hr, queue);
    printf(hr >= 0 && queue ? "QUEUE TEST PASSED\n" : "QUEUE TEST FAILED\n");
    return hr < 0;
}
