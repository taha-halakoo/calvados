// Calvados check: GTA VI's descriptor memory (title+0x1e86440): a placeholder reservation
// split with VirtualFree(MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER), each piece replaced
// (MEM_REPLACE_PLACEHOLDER | MEM_PHYSICAL) and backed by physical pages.
#include <windows.h>
#include <stdio.h>
__declspec(dllimport) void *XMemVirtualAlloc(void *base, SIZE_T size, DWORD type, ULONG64 attributes, DWORD protect);
__declspec(dllimport) BOOL XMemAllocatePhysicalPages(ULONG64 attributes, SIZE_T *count, ULONG64 *pages);
__declspec(dllimport) void *XMemMapPhysicalPages(void *address, SIZE_T count, const ULONG64 *pages);
int main(void) {
    const SIZE_T K64 = 0x10000, sizes[5] = {2 * K64, 1 * K64, 3 * K64, 1 * K64, 2 * K64};
    SIZE_T total = 0;
    for (int i = 0; i < 5; i++) total += sizes[i];
    char *base = XMemVirtualAlloc(0, total, 0x42000, 7, PAGE_NOACCESS);
    printf("placeholder %p (%zu KiB)\n", base, total / 1024);
    if (!base) return 1;
    char *at[5];
    char *p = base;
    for (int i = 0; i < 5; i++) {
        at[i] = p;
        if (i < 4 && !VirtualFree(p, sizes[i], MEM_RELEASE | 0x2)) { printf("split %d failed (%lu)\n", i, GetLastError()); return 1; }
        p += sizes[i];
    }
    for (int i = 0; i < 5; i++)
        if (XMemVirtualAlloc(at[i], sizes[i], 0x20406000, 0x27, 0x1004) != at[i]) { printf("replace %d failed\n", i); return 1; }
    SIZE_T count = total / K64;
    ULONG64 pages[64];
    if (!XMemAllocatePhysicalPages(0x280, &count, pages) || count != total / K64) { printf("physical pages: %zu\n", count); return 1; }
    ULONG64 *next = pages;
    for (int i = 0; i < 5; i++) {
        SIZE_T n = sizes[i] / K64;
        if (XMemMapPhysicalPages(at[i], n, next) != at[i]) { printf("map %d failed\n", i); return 1; }
        next += n;
    }
    for (int i = 0; i < 5; i++) memset(at[i], 'A' + i, sizes[i]);
    int ok = 1;
    for (int i = 0; i < 5; i++) ok &= at[i][0] == 'A' + i && at[i][sizes[i] - 1] == 'A' + i;
    printf(ok ? "PLACEHOLDER TEST PASSED\n" : "PLACEHOLDER TEST FAILED\n");
    return !ok;
}
