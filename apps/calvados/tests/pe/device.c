// Calvados check: the title's window, then D3D12XboxCreateDevice as a title calls it
// (larp-gpu on D3DMetal underneath), then a method of the device.
#include <windows.h>
#include <stdio.h>
__declspec(dllimport) extern const GUID IID_ID3D12Device;
__declspec(dllimport) long D3D12XboxCreateDevice(void *adapter, const void *params, const GUID *iid, void **device);
int main(void) {
    HWND w = CreateWindowExA(0, "GTA", "Americas", WS_OVERLAPPEDWINDOW, 0, 0, 3840, 2160, 0, 0, 0, 0);
    unsigned params[64] = {0x00020004};
    void *dev = 0;
    long hr = D3D12XboxCreateDevice(0, params, &IID_ID3D12Device, &dev);
    printf("window %p; D3D12XboxCreateDevice hr=%08lx device=%p\n", (void *)w, hr, dev);
    if (hr < 0 || !dev) return 1;
    void **vt = *(void ***)dev;
    unsigned long (*add_ref)(void *) = (unsigned long (*)(void *))vt[1];
    unsigned long (*release)(void *) = (unsigned long (*)(void *))vt[2];
    unsigned long r = add_ref(dev);
    printf("AddRef -> %lu, Release -> %lu\n", r, release(dev));
    printf("DEVICE TEST PASSED\n");
    return 0;
}
