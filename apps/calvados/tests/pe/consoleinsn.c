// Calvados check: the console's instructions Rosetta lacks (clzero loop as GTA VI writes
// it, a lone clzero, monitorx/mwaitx, rdpru, SSE4a extrq/insertq).
#include <stdio.h>
#include <string.h>
#include <stdint.h>
static unsigned char buf[1 << 16] __attribute__((aligned(64)));
static void zero_loop(void *start, void *end) {
    register void *r10 __asm__("r10") = end;
    __asm__ volatile("1: .byte 0x0f,0x01,0xfc, 0x48,0x83,0xc0,0x40, 0x4c,0x39,0xd0, 0x72,0xf4"
                     : "+a"(start) : "r"(r10) : "memory", "cc");
}
int main(void) {
    int ok = 1;
    for (int round = 0; round < 2000; round++) {
        memset(buf, 0xaa, sizeof buf);
        zero_loop(buf + 1000, buf + 50000);              // rax 1000, 1064 ... 49960: lines 960 to 49983
        if (buf[959] != 0xaa || buf[960] != 0 || buf[49983] != 0 || buf[49984] != 0xaa) { ok = 0; break; }
    }
    printf("clzero loop: %s\n", ok ? "range zeroed exactly, 2000 times" : "WRONG");
    memset(buf, 0xbb, 256);
    void *p = buf + 70;
    __asm__ volatile(".byte 0x0f,0x01,0xfc" :: "a"(p) : "memory");
    int one = buf[63] == 0xbb && buf[64] == 0 && buf[127] == 0 && buf[128] == 0xbb;
    printf("lone clzero: %s\n", one ? "its line zeroed" : "WRONG");
    for (int i = 0; i < 100000; i++) {
        __asm__ volatile(".byte 0x0f,0x01,0xfa" :: "a"(buf), "c"(0), "d"(0));
        __asm__ volatile(".byte 0x0f,0x01,0xfb" :: "a"(0), "b"(0), "c"(0));
    }
    printf("monitorx/mwaitx: 100000 rounds\n");
    uint32_t lo1, hi1, lo2, hi2;
    __asm__ volatile(".byte 0x0f,0x01,0xfd" : "=a"(lo1), "=d"(hi1) : "c"(1));
    for (volatile int i = 0; i < 100000; i++) {}
    __asm__ volatile(".byte 0x0f,0x01,0xfd" : "=a"(lo2), "=d"(hi2) : "c"(1));
    uint64_t a = ((uint64_t)hi1 << 32) | lo1, b = ((uint64_t)hi2 << 32) | lo2;
    printf("rdpru: %s\n", b > a ? "a count that moves" : "WRONG");
    uint64_t v = 0x1122334455667788ull, x0, x1;
    __asm__ volatile("movq %2, %%xmm0\n\t.byte 0x66,0x0f,0x78,0xc0,0x08,0x10\n\tmovq %%xmm0, %0\n\t"
                     "movq %3, %%xmm1\n\t.byte 0xf2,0x0f,0x78,0xc8,0x08,0x20\n\tmovq %%xmm1, %1"
                     : "=r"(x0), "=r"(x1) : "r"(v), "r"(0ull) : "xmm0", "xmm1");
    int sse = x0 == 0x66 && x1 == (0x66ull << 32);
    printf("extrq/insertq: %s\n", sse ? "right" : "WRONG");
    ok = ok && one && b > a && sse;
    printf(ok ? "CONSOLE INSN TEST PASSED\n" : "CONSOLE INSN TEST FAILED\n");
    return !ok;
}
