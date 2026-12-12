// Calvados check: a fault no vectored handler takes goes to the title's unhandled-
// exception filter (GTA VI's is Breakpad, its crash reporter), and Calvados says what
// the fault was first: the filter may end the process its own way (Breakpad writes its
// report, then breakpoints), after which only that breakpoint would be known.
#include <windows.h>
#include <stdio.h>
static volatile int *target;
static LONG CALLBACK passer(EXCEPTION_POINTERS *p) { return EXCEPTION_CONTINUE_SEARCH; }
static LONG WINAPI reporter(EXCEPTION_POINTERS *p) {
    EXCEPTION_RECORD *r = p->ExceptionRecord;
    int ok = r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION && r->NumberParameters >= 2 &&
             r->ExceptionInformation[0] == 1 && r->ExceptionInformation[1] == (ULONG_PTR)target;
    printf(ok ? "CRASH FILTER TEST PASSED\n" : "CRASH FILTER TEST FAILED\n");
    fflush(stdout);
    __debugbreak(); // as Breakpad does after its report
    return EXCEPTION_EXECUTE_HANDLER;
}
__declspec(noinline) static void fault(void) { *target = 1; }
int main(void) {
    target = (volatile int *)VirtualAlloc(0, 4096, MEM_RESERVE, PAGE_NOACCESS);
    AddVectoredExceptionHandler(1, passer);
    SetUnhandledExceptionFilter(reporter);
    fault();
    printf("CRASH FILTER TEST FAILED (went on)\n");
    return 1;
}
