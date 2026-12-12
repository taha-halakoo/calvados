// Calvados check: access violations go to vectored handlers, as larp-gpu's write tracking
// needs (pages made read-only; the handler notes the write, unprotects and continues).
#include <windows.h>
#include <stdio.h>
#define PAGES 64
static char *mem;
static volatile LONG faults, wrong;
static LONG CALLBACK tracker(EXCEPTION_POINTERS *p) {
    EXCEPTION_RECORD *r = p->ExceptionRecord;
    if (r->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || r->NumberParameters < 2) return EXCEPTION_CONTINUE_SEARCH;
    char *at = (char *)r->ExceptionInformation[1];
    if (at < mem || at >= mem + PAGES * 4096) return EXCEPTION_CONTINUE_SEARCH;
    if (r->ExceptionInformation[0] != 1) InterlockedIncrement(&wrong); // a write
    DWORD old;
    VirtualProtect((void *)((ULONG_PTR)at & ~4095ull), 4096, PAGE_READWRITE, &old);
    InterlockedIncrement(&faults);
    return EXCEPTION_CONTINUE_EXECUTION;
}
static DWORD WINAPI writer(void *p) {
    for (int i = PAGES / 2; i < PAGES; i++) mem[i * 4096 + 100] = (char)i;
    return 0;
}
int main(void) {
    mem = VirtualAlloc(0, PAGES * 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(mem, PAGES * 4096, PAGE_READONLY, &old);
    AddVectoredExceptionHandler(1, tracker);
    double x = 1.5;
    for (int i = 0; i < PAGES / 2; i++) { mem[i * 4096 + 100] = (char)i; x *= 1.01; }
    HANDLE t = CreateThread(0, 0, writer, 0, 0, 0);
    WaitForSingleObject(t, 5000);
    int landed = 1;
    for (int i = 0; i < PAGES; i++) landed &= mem[i * 4096 + 100] == (char)i;
    printf("%ld faults (one per page), %ld not writes, writes %s, float %s\n", faults, wrong, landed ? "landed" : "LOST", x > 1.5 ? "intact" : "WRONG");
    int ok = faults == PAGES && wrong == 0 && landed && x > 1.5;
    printf(ok ? "GUARD PAGE TEST PASSED\n" : "GUARD PAGE TEST FAILED\n");
    return !ok;
}
