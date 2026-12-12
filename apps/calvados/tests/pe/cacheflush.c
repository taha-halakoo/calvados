// Calvados check: CLWB (as GTA VI: 66 41 0F AE 31 = clwb (%r9)) and CLFLUSHOPT over a
// buffer, many times; Rosetta has neither.
#include <stdio.h>
#include <string.h>
static char buf[1 << 16] __attribute__((aligned(64)));
int main(void) {
    memset(buf, 7, sizeof buf);
    for (int round = 0; round < 2000; round++)
        for (char *p = buf; p < buf + sizeof buf; p += 64) {
            register char *r9 __asm__("r9") = p;
            __asm__ volatile(".byte 0x66, 0x41, 0x0f, 0xae, 0x31" :: "r"(r9) : "memory");
            __asm__ volatile(".byte 0x66, 0x0f, 0xae, 0x38" :: "a"(p) : "memory"); /* clflushopt (%rax) */
        }
    printf("%s\n", buf[100] == 7 ? "CACHE FLUSH TEST PASSED" : "CACHE FLUSH TEST FAILED");
    return 0;
}
