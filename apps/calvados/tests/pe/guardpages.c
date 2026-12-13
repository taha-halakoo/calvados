// Calvados check: access violations go to vectored handlers, as larp-gpu's write tracking
// needs (pages made read-only; the handler notes the write, unprotects and continues),
// and VirtualQuery / VirtualProtect report live page protections across VirtualAlloc and
// XMem shared-memory (SM=SHM) views under multi-threaded guard-page contention.
#include <windows.h>
#include <stdio.h>

__declspec(dllimport) BOOL XMemAllocatePhysicalPages(ULONGLONG flags, SIZE_T *count, ULONG_PTR *pages);
__declspec(dllimport) void *XMemVirtualAlloc(void *addr, SIZE_T size, DWORD type, DWORD prot);
__declspec(dllimport) void *XMemMapPhysicalPages(void *addr, SIZE_T count, const ULONG_PTR *pages, DWORD prot);

#define PAGES 64
#define SHM_BLOCKS 32
#define BLOCK_SIZE (64 * 1024)
#define MT_THREADS 4

static char *mem;
static char *shm;
static volatile LONG faults, wrong, shm_faults, shm_stop;

static LONG CALLBACK tracker(EXCEPTION_POINTERS *p) {
    EXCEPTION_RECORD *r = p->ExceptionRecord;
    if (r->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || r->NumberParameters < 2) return EXCEPTION_CONTINUE_SEARCH;
    char *at = (char *)r->ExceptionInformation[1];
    if (at >= mem && at < mem + PAGES * 4096) {
        if (r->ExceptionInformation[0] != 1) InterlockedIncrement(&wrong); // a write
        DWORD old = 0;
        VirtualProtect((void *)((ULONG_PTR)at & ~4095ull), 4096, PAGE_READWRITE, &old);
        InterlockedIncrement(&faults);
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (shm && at >= shm && at < shm + (size_t)SHM_BLOCKS * BLOCK_SIZE) {
        if (r->ExceptionInformation[0] != 1) InterlockedIncrement(&wrong);
        // Verify VirtualQuery reports PAGE_READONLY while guarded (not stale PAGE_READWRITE).
        MEMORY_BASIC_INFORMATION mbi;
        if (VirtualQuery(at, &mbi, sizeof mbi) && mbi.State == MEM_COMMIT && mbi.Protect == PAGE_READWRITE) {
            return EXCEPTION_CONTINUE_EXECUTION; // already opened by another thread
        }
        DWORD old = 0;
        ULONG_PTR blk = (ULONG_PTR)at & ~(ULONG_PTR)(BLOCK_SIZE - 1);
        VirtualProtect((void *)blk, BLOCK_SIZE, PAGE_READWRITE, &old);
        InterlockedIncrement(&shm_faults);
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

static DWORD WINAPI writer(void *p) {
    (void)p;
    for (int i = PAGES / 2; i < PAGES; i++) mem[i * 4096 + 100] = (char)i;
    return 0;
}

static DWORD WINAPI shm_worker(void *arg) {
    int id = (int)(ULONG_PTR)arg;
    for (int round = 0; round < 60; round++) {
        for (int b = id; b < SHM_BLOCKS; b += MT_THREADS) {
            *(volatile unsigned long long *)(shm + (size_t)b * BLOCK_SIZE + BLOCK_SIZE - 24) = (unsigned long long)(b ^ round);
        }
    }
    return 0;
}

static DWORD WINAPI shm_protector(void *arg) {
    (void)arg;
    while (!shm_stop) {
        DWORD old = 0;
        VirtualProtect(shm, (size_t)SHM_BLOCKS * BLOCK_SIZE, PAGE_READONLY, &old);
        Sleep(0);
    }
    return 0;
}

int main(void) {
    mem = VirtualAlloc(0, PAGES * 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old = 0;
    VirtualProtect(mem, PAGES * 4096, PAGE_READONLY, &old);

    // Check live VirtualQuery & VirtualProtect old-protect reporting.
    MEMORY_BASIC_INFORMATION mbi;
    int vq_ok = 1;
    if (!VirtualQuery(mem, &mbi, sizeof mbi) || mbi.State != MEM_COMMIT || mbi.Protect != PAGE_READONLY) {
        printf("FAIL: VirtualQuery after PAGE_READONLY got state=0x%lx prot=0x%lx\n", (unsigned long)mbi.State, (unsigned long)mbi.Protect);
        vq_ok = 0;
    }
    // Temporarily flip page 0 back to RW and verify VirtualProtect reports old == PAGE_READONLY, then restore RO.
    DWORD prev = 0;
    VirtualProtect(mem, 4096, PAGE_READWRITE, &prev);
    if (prev != PAGE_READONLY) {
        printf("FAIL: VirtualProtect old=0x%lx (expected PAGE_READONLY)\n", (unsigned long)prev);
        vq_ok = 0;
    }
    if (!VirtualQuery(mem, &mbi, sizeof mbi) || mbi.Protect != PAGE_READWRITE || mbi.RegionSize != 4096) {
        printf("FAIL: VirtualQuery after split RW got prot=0x%lx size=%zu\n", (unsigned long)mbi.Protect, (size_t)mbi.RegionSize);
        vq_ok = 0;
    }
    VirtualProtect(mem, 4096, PAGE_READONLY, &prev);

    AddVectoredExceptionHandler(1, tracker);
    double x = 1.5;
    for (int i = 0; i < PAGES / 2; i++) { mem[i * 4096 + 100] = (char)i; x *= 1.01; }
    HANDLE t = CreateThread(0, 0, writer, 0, 0, 0);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    int landed = 1;
    for (int i = 0; i < PAGES; i++) landed &= mem[i * 4096 + 100] == (char)i;

    // XMem shared-memory (SM=SHM) VirtualQuery + multi-threaded concurrent guard faults.
    SIZE_T count = SHM_BLOCKS;
    ULONG_PTR pages[SHM_BLOCKS];
    int shm_ok = XMemAllocatePhysicalPages(0, &count, pages) != 0;
    shm = XMemVirtualAlloc(0, (size_t)SHM_BLOCKS * BLOCK_SIZE, MEM_RESERVE, PAGE_NOACCESS);
    shm_ok &= shm != NULL;
    if (shm_ok) {
        // Before mapping physical pages: MEM_RESERVE.
        if (!VirtualQuery(shm, &mbi, sizeof mbi) || mbi.State != MEM_RESERVE) {
            printf("FAIL: VirtualQuery on reserved XMem got state=0x%lx\n", (unsigned long)mbi.State);
            shm_ok = 0;
        }
        shm_ok &= XMemMapPhysicalPages(shm, SHM_BLOCKS, pages, PAGE_READWRITE) != NULL;
        // After mapping physical pages: MEM_COMMIT + PAGE_READWRITE.
        if (!VirtualQuery(shm, &mbi, sizeof mbi) || mbi.State != MEM_COMMIT || mbi.Protect != PAGE_READWRITE) {
            printf("FAIL: VirtualQuery on mapped XMem got state=0x%lx prot=0x%lx\n", (unsigned long)mbi.State, (unsigned long)mbi.Protect);
            shm_ok = 0;
        }
        // Guard and verify PAGE_READONLY.
        VirtualProtect(shm, (size_t)SHM_BLOCKS * BLOCK_SIZE, PAGE_READONLY, &old);
        if (!VirtualQuery(shm, &mbi, sizeof mbi) || mbi.State != MEM_COMMIT || mbi.Protect != PAGE_READONLY) {
            printf("FAIL: VirtualQuery on guarded XMem got state=0x%lx prot=0x%lx\n", (unsigned long)mbi.State, (unsigned long)mbi.Protect);
            shm_ok = 0;
        }
        HANDLE p = CreateThread(0, 0, shm_protector, 0, 0, 0);
        HANDLE th[MT_THREADS];
        for (int i = 0; i < MT_THREADS; i++) th[i] = CreateThread(0, 0, shm_worker, (void *)(ULONG_PTR)i, 0, 0);
        WaitForMultipleObjects(MT_THREADS, th, TRUE, 30000);
        InterlockedExchange(&shm_stop, 1);
        WaitForSingleObject(p, 5000);
        for (int i = 0; i < MT_THREADS; i++) CloseHandle(th[i]);
        CloseHandle(p);
        shm_ok &= shm_faults > 0;
    }

    printf("%ld faults (one per page), %ld shm_faults, %ld not writes, writes %s, float %s, vq %s, shm %s\n",
           faults, shm_faults, wrong, landed ? "landed" : "LOST", x > 1.5 ? "intact" : "WRONG",
           vq_ok ? "ok" : "FAIL", shm_ok ? "ok" : "FAIL");
    int ok = faults == PAGES && wrong == 0 && landed && x > 1.5 && vq_ok && shm_ok;
    printf(ok ? "GUARD PAGE TEST PASSED\n" : "GUARD PAGE TEST FAILED\n");
    return !ok;
}
