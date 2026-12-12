// Calvados check: the console's audio hardware (AcpHal.dll): the APU heap, SHAPE
// context arrays and the audio coprocessor's command queue, as GTA VI and fmod use them.
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
// pop_message and ApuIsVirtualAddressValid return a C++ bool (in al only).
HRESULT ApuCreateHeap(UINT32 cached, UINT32 non_cached);
HRESULT ApuAlloc(void **out, UINT32 *apu, UINT32 size, UINT32 align, UINT32 flags);
void ApuFree(void *p);
void *ApuMapApuAddress(UINT32 apu);
UINT32 ApuMapVirtualAddress(const void *p);
_Bool ApuIsVirtualAddressValid(const void *p, UINT32 align);
#pragma pack(push, 1)
typedef struct { UINT32 counts[6]; void *arrays[6]; UINT32 apu[6]; } ShapeContexts;
#pragma pack(pop)
HRESULT AcpHalAllocateShapeContexts(ShapeContexts *c);
HRESULT AcpHalReleaseShapeContexts(void);
typedef struct { UINT32 kind, dropped, usec; uint8_t data[16]; } Message;
typedef struct Acp Acp;
typedef struct {
    HRESULT (*connect)(Acp *, UINT32, UINT32);
    HRESULT (*disconnect)(Acp *);
    HRESULT (*submit)(Acp *, UINT32, UINT64, UINT32, const void *, UINT32);
    _Bool (*pop_message)(Acp *, Message *);
    UINT32 (*message_count)(Acp *);
    void (*release)(Acp *);
} AcpMethods;
struct Acp { const AcpMethods *v; };
HRESULT AcpHalCreate(Acp **out);
static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL: "); printf(__VA_ARGS__); printf("\n"); } } while (0)
int main(void) {
    CHECK(ApuCreateHeap(0, 0) == E_INVALIDARG, "an empty heap is refused");
    CHECK(ApuCreateHeap(16 << 20, 1 << 20) == S_OK, "heap created");
    CHECK(ApuCreateHeap(16 << 20, 1 << 20) == (HRESULT)0x8ACA0001, "a second heap: already allocated");
    void *a = 0, *b = 0; UINT32 aa = 0, ab = 0;
    CHECK(ApuAlloc(&a, &aa, 1000, 256, 0) == S_OK && a && aa, "alloc a");
    CHECK(ApuAlloc(&b, &ab, 64 << 10, 4096, 0) == S_OK && b && ab, "alloc b");
    CHECK(aa % 256 == 0 && ab % 4096 == 0, "device addresses aligned (%x %x)", aa, ab);
    CHECK(((uint8_t *)b)[100] == 0, "blocks zeroed");
    CHECK(ApuMapApuAddress(aa + 10) == (uint8_t *)a + 10, "device to host");
    CHECK(ApuMapVirtualAddress((uint8_t *)b + 20) == ab + 20, "host to device");
    CHECK(ApuIsVirtualAddressValid(b, 4096) && !ApuIsVirtualAddressValid(&fails, 0), "validity");
    memset(a, 0x5a, 1000);
    ApuFree(a);
    CHECK(ApuMapApuAddress(aa) == 0, "freed block unmapped");

    ShapeContexts c = {{4, 0, 0, 8, 16, 0}};
    CHECK(AcpHalAllocateShapeContexts(&c) == S_OK, "shape contexts");
    CHECK(c.arrays[0] && c.arrays[3] && c.arrays[4] && !c.arrays[1], "arrays for the asked units");
    CHECK(ApuMapApuAddress(c.apu[4]) == c.arrays[4], "XMA array in the heap");

    Acp *acp = 0;
    CHECK(AcpHalCreate(&acp) == S_OK && acp, "coprocessor");
    CHECK(acp->v->connect(acp, 64, 32) == S_OK, "connect");
    UINT32 mask = 0x10 | 0x02; // command completed, flowgraph completed
    acp->v->submit(acp, 2, 0, 0, &mask, 0); // register messages
    UINT32 *note = 0; UINT32 note_apu = 0;
    ApuAlloc((void **)&note, &note_apu, 4, 4, 0);
    UINT32 flowgraph[2] = {0, 0x1234};
    CHECK(acp->v->submit(acp, 1, 77, 0, flowgraph, note_apu) == S_OK, "load flowgraph");
    CHECK(*(volatile UINT32 *)note == 1, "notification word set");
    CHECK(acp->v->message_count(acp) == 2, "two messages (%u)", acp->v->message_count(acp));
    Message m;
    CHECK(acp->v->pop_message(acp, &m) && m.kind == 0x02 && *(UINT32 *)m.data == 0x1234, "flowgraph completed");
    CHECK(acp->v->pop_message(acp, &m) && m.kind == 0x10 && *(UINT64 *)(m.data + 4) == 77, "command 77 completed");
    CHECK(!acp->v->pop_message(acp, &m), "queue empty");
    CHECK(acp->v->disconnect(acp) == S_OK, "disconnect");
    acp->v->release(acp);
    CHECK(AcpHalReleaseShapeContexts() == S_OK, "release contexts");
    printf(fails ? "ACPHAL TEST FAILED (%d)\n" : "ACPHAL TEST PASSED\n", fails);
    return fails != 0;
}
