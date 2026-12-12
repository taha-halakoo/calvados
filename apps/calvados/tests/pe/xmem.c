// Calvados check: XMem (virtual memory with console flags, physical pages, the title's allocator).
#include <windows.h>
#include <stdio.h>
#include <string.h>
static int failed;
#define CHECK(c, what) do { int _ok = (c); printf("  %s %s\n", _ok ? "ok  " : "FAIL", what); if (!_ok) failed++; } while (0)
__declspec(dllimport) void *XMemVirtualAlloc(void *, SIZE_T, DWORD, ULONG64, DWORD);
__declspec(dllimport) BOOL XMemAllocatePhysicalPages(ULONG64, SIZE_T *, ULONG64 *);
__declspec(dllimport) void *XMemMapPhysicalPages(void *, SIZE_T, const ULONG64 *);
__declspec(dllimport) void *XMemAlloc(SIZE_T, ULONG64);
__declspec(dllimport) void XMemFree(void *, ULONG64);
int main(void) {
    char *a = XMemVirtualAlloc(0, 1 << 20, MEM_RESERVE | MEM_COMMIT, 0, PAGE_READWRITE);
    CHECK(a != 0 && (ULONG_PTR)a >= (1ull << 32), "XMemVirtualAlloc: above 4 GiB by default");
    memset(a, 1, 1 << 20); CHECK(a[(1 << 20) - 1] == 1, "its memory is usable");
    char *low = XMemVirtualAlloc(0, 16 << 20, MEM_RESERVE | MEM_COMMIT, 4 /* 32-bit */, PAGE_READWRITE);
    CHECK(low != 0 && (ULONG_PTR)low < (1ull << 32), "ADDRESS_32BIT: below 4 GiB");
    char *big = XMemVirtualAlloc(0, 0xb900000, 0x42000, 7, PAGE_NOACCESS);
    CHECK(big != 0 && (ULONG_PTR)big < (1ull << 32), "185 MiB placeholder below 4 GiB (the descriptor heaps)");
    char *r = XMemVirtualAlloc(0, 4 << 20, MEM_RESERVE, 0, PAGE_READWRITE);
    SIZE_T count = 64; ULONG64 pages[64];
    CHECK(XMemAllocatePhysicalPages(0, &count, pages) && count == 64, "64 physical pages");
    CHECK(XMemMapPhysicalPages(r, 64, pages) == r, "mapped into a reservation");
    char *alias = XMemVirtualAlloc(0, 4 << 20, MEM_RESERVE, 0, PAGE_READWRITE);
    XMemMapPhysicalPages(alias, 64, pages);
    strcpy(r + 12345, "shared"); CHECK(!strcmp(alias + 12345, "shared"), "two mappings of the same pages alias");
    void *p = XMemAlloc(1000, 0); CHECK(p != 0, "XMemAlloc"); memset(p, 2, 1000); XMemFree(p, 0);
    void *q = XMemAlloc(4096, 0x1Full << 24); CHECK(q && ((ULONG_PTR)q & 0xfff) == 0, "XMemAlloc honours alignment"); XMemFree(q, 0x1Full << 24);
    printf(failed ? "XMEM TEST FAILED\n" : "XMEM TEST PASSED\n");
    return failed;
}
