// Calvados check: the Windows core a title leans on (UCRT, kernel, threads, sync).
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
static int failed;
#define CHECK(c, what) do { int _ok = (c); printf("  %s %s\n", _ok ? "ok  " : "FAIL", what); if (!_ok) failed++; } while (0)
static int cmp(const void *a, const void *b) { return *(const int *)a - *(const int *)b; }
static CRITICAL_SECTION cs; static long counter;
static DWORD WINAPI adder(void *p) { for (int i = 0; i < 10000; i++) { EnterCriticalSection(&cs); counter++; LeaveCriticalSection(&cs); } return 7; }
static SRWLOCK srw = SRWLOCK_INIT; static CONDITION_VARIABLE cv = CONDITION_VARIABLE_INIT; static int ready;
static DWORD WINAPI signaller(void *p) { Sleep(10); AcquireSRWLockExclusive(&srw); ready = 1; ReleaseSRWLockExclusive(&srw); WakeConditionVariable(&cv); return 0; }
static INIT_ONCE once = INIT_ONCE_STATIC_INIT; static volatile long once_runs;
static BOOL CALLBACK init(PINIT_ONCE o, void *p, void **c) { InterlockedIncrement(&once_runs); return TRUE; }
static DWORD WINAPI onceer(void *p) { InitOnceExecuteOnce(&once, init, 0, 0); return 0; }
int main(void) {
    printf("Calvados core self-test\n");
    char buf[128];
    snprintf(buf, sizeof buf, "%d|%5.2f|%-4s|%x|%llu|%.6e|%g|%c|%%", -42, 3.14159, "ab", 255, 18446744073709551615ull, 12345.678, 0.0001234, 'Z');
    CHECK(!strcmp(buf, "-42| 3.14|ab  |ff|18446744073709551615|1.234568e+04|0.0001234|Z|%"), buf);
    int i1; float f1; char s1[16];
    CHECK(sscanf("12 2.5 word", "%d %f %15s", &i1, &f1, s1) == 3 && i1 == 12 && f1 == 2.5f && !strcmp(s1, "word"), "sscanf %d %f %s");
    int arr[] = {5, 3, 9, 1, 7}; qsort(arr, 5, sizeof *arr, cmp);
    CHECK(arr[0] == 1 && arr[4] == 9, "qsort with a Windows-ABI comparator");
    char *m = malloc(16); strcpy(m, "keep"); m = realloc(m, 1 << 20);
    CHECK(m && !strcmp(m, "keep"), "malloc/realloc keep data"); free(m);
    CHECK(strtod("2.75", 0) == 2.75 && atoi("-17") == -17, "strtod/atoi");
    time_t t = 86400 * 365; struct tm *g = gmtime(&t);
    CHECK(g && g->tm_year == 71 && g->tm_yday == 0, "time/gmtime");
    SetLastError(1234); CHECK(GetLastError() == 1234, "SetLastError/GetLastError in the TEB");
    LARGE_INTEGER f, a, b; QueryPerformanceFrequency(&f); QueryPerformanceCounter(&a); Sleep(20); QueryPerformanceCounter(&b);
    double ms = (double)(b.QuadPart - a.QuadPart) * 1000.0 / f.QuadPart;
    CHECK(ms >= 15 && ms < 500, "QPC + Sleep(20)");
    InitializeCriticalSection(&cs);
    HANDLE th[4]; for (int i = 0; i < 4; i++) th[i] = CreateThread(0, 0, adder, 0, 0, 0);
    CHECK(WaitForMultipleObjects(4, th, TRUE, 10000) == WAIT_OBJECT_0, "4 threads finish (WaitForMultipleObjects)");
    CHECK(counter == 40000, "critical section keeps 40000 increments exact");
    DWORD code = 0; GetExitCodeThread(th[0], &code); CHECK(code == 7, "thread exit code");
    HANDLE s = CreateThread(0, 0, signaller, 0, 0, 0);
    AcquireSRWLockExclusive(&srw); while (!ready) SleepConditionVariableSRW(&cv, &srw, 5000, 0); ReleaseSRWLockExclusive(&srw);
    WaitForSingleObject(s, 5000); CHECK(ready, "SRW lock + condition variable");
    HANDLE o[3]; for (int i = 0; i < 3; i++) o[i] = CreateThread(0, 0, onceer, 0, 0, 0);
    WaitForMultipleObjects(3, o, TRUE, 5000); CHECK(once_runs == 1, "InitOnceExecuteOnce runs once across threads");
    HANDLE ev = CreateEventW(0, FALSE, FALSE, 0);
    CHECK(WaitForSingleObject(ev, 30) == WAIT_TIMEOUT, "event wait times out");
    SetEvent(ev); CHECK(WaitForSingleObject(ev, 0) == WAIT_OBJECT_0 && WaitForSingleObject(ev, 0) == WAIT_TIMEOUT, "auto-reset event");
    WCHAR w[16]; int n = MultiByteToWideChar(CP_UTF8, 0, "h\xc3\xa9llo", -1, w, 16);
    CHECK(n == 6 && w[1] == 0xe9, "MultiByteToWideChar UTF-8");
    printf(failed ? "SELF-TEST FAILED\n" : "SELF-TEST PASSED\n");
    return failed;
}
