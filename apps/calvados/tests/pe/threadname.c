// Calvados check: MSVC's "set thread name" exception (0x406D1388) returns to the caller.
#include <windows.h>
#include <stdio.h>
typedef struct { DWORD type; LPCSTR name; DWORD thread; DWORD flags; } THREADNAME_INFO;
static void name_thread(DWORD id, const char *name) {
    THREADNAME_INFO info = {0x1000, name, id, 0};
    RaiseException(0x406D1388, 0, sizeof info / sizeof(ULONG_PTR), (const ULONG_PTR *)&info);
}
static volatile int worker_done;
static DWORD WINAPI worker(void *p) { name_thread((DWORD)-1, "RenderThread"); worker_done = 1; return 0; }
int main(void) {
    name_thread((DWORD)-1, "MainThread");
    name_thread(GetCurrentThreadId(), "Main again");
    HANDLE t = CreateThread(0, 0, worker, 0, 0, 0);
    WaitForSingleObject(t, 5000);
    printf(worker_done ? "THREAD NAME TEST PASSED\n" : "THREAD NAME TEST FAILED\n");
    return !worker_done;
}
