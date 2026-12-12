// Spike 2: a full D3D12 frame on D3DMetal in-process (no Wine): clear a render target, copy it
// back, check the pixels. All D3D12 methods use the Microsoft x64 convention (ms_abi).
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <dlfcn.h>
#include <time.h>
#define MS __attribute__((ms_abi))
typedef struct { uint32_t d1; uint16_t d2, d3; uint8_t d4[8]; } GUID;
typedef long HRESULT;
#define VT(o) (*(void ***)(o))
#define CALL(o, slot, type, ...) ((type)VT(o)[slot])(o, ##__VA_ARGS__)
static void *h;
static const GUID *iid(const char *n) { return dlsym(h, n); }
#define OK(x, what) do { HRESULT _r = (x); printf("  %-34s hr=0x%08lx\n", what, (unsigned long)_r & 0xffffffff); if (_r < 0) return 1; } while (0)
typedef struct { uint64_t ptr; } CPU_H;
typedef struct { uint32_t type; uint32_t cpu_page; uint32_t pool; uint32_t creation_node, visible_node; } HEAP_PROPS;
typedef struct { uint32_t dim; uint64_t align, width; uint32_t height; uint16_t depth, mips; uint32_t format; uint32_t count, quality; uint32_t layout, flags; } RES_DESC;
int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    h = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!h) { printf("dlopen failed\n"); return 1; }
    HRESULT (MS *create)(void *, uint32_t, const GUID *, void **) = dlsym(h, "D3D12CreateDevice");
    void *dev = 0, *q = 0, *alloc = 0, *list = 0, *heap = 0, *rt = 0, *rb = 0, *fence = 0;
    OK(create(0, 0xc000, iid("IID_ID3D12Device"), &dev), "D3D12CreateDevice");
    uint32_t qd[4] = {0, 0, 0, 0};
    OK(CALL(dev, 8, HRESULT (MS *)(void *, void *, const GUID *, void **), qd, iid("IID_ID3D12CommandQueue"), &q), "CreateCommandQueue");
    OK(CALL(dev, 9, HRESULT (MS *)(void *, uint32_t, const GUID *, void **), 0, iid("IID_ID3D12CommandAllocator"), &alloc), "CreateCommandAllocator");
    OK(CALL(dev, 12, HRESULT (MS *)(void *, uint32_t, uint32_t, void *, void *, const GUID *, void **), 0, 0, alloc, 0, iid("IID_ID3D12GraphicsCommandList"), &list), "CreateCommandList");
    uint32_t hd[4] = {2 /* RTV */, 1, 0, 0};
    OK(CALL(dev, 14, HRESULT (MS *)(void *, void *, const GUID *, void **), hd, iid("IID_ID3D12DescriptorHeap"), &heap), "CreateDescriptorHeap (RTV)");
    HEAP_PROPS dflt = {1 /* DEFAULT */, 0, 0, 1, 1}, readback = {3 /* READBACK */, 0, 0, 1, 1};
    RES_DESC tex = {3 /* TEXTURE2D */, 0, 64, 64, 1, 1, 28 /* R8G8B8A8_UNORM */, 1, 0, 0, 1 /* ALLOW_RENDER_TARGET */};
    float clear[4] = {0.2f, 0.6f, 1.0f, 1.0f};
    struct { uint32_t format; float color[4]; } cv = {28, {0.2f, 0.6f, 1.0f, 1.0f}};
    OK(CALL(dev, 27, HRESULT (MS *)(void *, void *, uint32_t, void *, uint32_t, void *, const GUID *, void **),
            &dflt, 0, &tex, 4 /* RENDER_TARGET */, &cv, iid("IID_ID3D12Resource"), &rt), "CreateCommittedResource (64x64 RT)");
    RES_DESC buf = {1 /* BUFFER */, 0, 256 * 64, 1, 1, 1, 0, 1, 0, 1 /* ROW_MAJOR */, 0};
    OK(CALL(dev, 27, HRESULT (MS *)(void *, void *, uint32_t, void *, uint32_t, void *, const GUID *, void **),
            &readback, 0, &buf, 0x400 /* COPY_DEST */, 0, iid("IID_ID3D12Resource"), &rb), "CreateCommittedResource (readback)");
    CPU_H rtv;   // struct-returning method: hidden result pointer after `this` (MSVC C++ ABI)
    CALL(heap, 9, void (MS *)(void *, CPU_H *), &rtv);
    CALL(dev, 20, void (MS *)(void *, void *, void *, CPU_H), rt, 0, rtv);
    CALL(list, 48, void (MS *)(void *, CPU_H, const float *, uint32_t, void *), rtv, clear, 0, 0);
    struct { uint32_t type, flags; void *res; uint32_t sub, before, after; } barrier = {0, 0, rt, 0xffffffff, 4, 0x800 /* COPY_SOURCE */};
    CALL(list, 26, void (MS *)(void *, uint32_t, void *), 1, &barrier);
    struct { void *res; uint32_t type; uint32_t pad; uint64_t offset; uint32_t format, width, height, depth, row_pitch; } dst = {rb, 1, 0, 0, 28, 64, 64, 1, 256};
    struct { void *res; uint32_t type; uint32_t pad; uint32_t sub; uint32_t pad2[7]; } src = {rt, 0, 0, 0};
    CALL(list, 16, void (MS *)(void *, void *, uint32_t, uint32_t, uint32_t, void *, void *), &dst, 0, 0, 0, &src, 0);
    OK(CALL(list, 9, HRESULT (MS *)(void *)), "Close");
    void *lists[1] = {list};
    CALL(q, 10, void (MS *)(void *, uint32_t, void **), 1, lists);
    OK(CALL(dev, 36, HRESULT (MS *)(void *, uint64_t, uint32_t, const GUID *, void **), 0, 0, iid("IID_ID3D12Fence"), &fence), "CreateFence");
    OK(CALL(q, 14, HRESULT (MS *)(void *, void *, uint64_t), fence, 1), "Signal");
    for (int i = 0; i < 2000 && CALL(fence, 8, uint64_t (MS *)(void *)) < 1; i++) { struct timespec t = {0, 1000000}; nanosleep(&t, 0); }
    printf("  GPU finished: %s\n", CALL(fence, 8, uint64_t (MS *)(void *)) >= 1 ? "yes" : "NO");
    uint8_t *data = 0; uint64_t range[2] = {0, 256 * 64};
    OK(CALL(rb, 8, HRESULT (MS *)(void *, uint32_t, void *, void **), 0, range, (void **)&data), "Map readback");
    printf("  pixel (0,0)   = %3u %3u %3u %3u\n", data[0], data[1], data[2], data[3]);
    printf("  pixel (63,63) = %3u %3u %3u %3u\n", data[63 * 256 + 252], data[63 * 256 + 253], data[63 * 256 + 254], data[63 * 256 + 255]);
    int good = data[0] == 51 && data[1] == 153 && data[2] == 255 && data[3] == 255;
    printf("%s\n", good ? "SPIKE 2: a D3D12 frame rendered on D3DMetal in-process, pixels correct" : "SPIKE 2: pixels wrong");
    return !good;
}
