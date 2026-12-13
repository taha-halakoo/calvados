// Calvados check: int3 dispatched to the title's own exception handlers. A breakpoint no
// vectored handler takes is stepped over, as an attached debugger would, not given to the
// unhandled-exception filter (seh.rs; CALVADOS_BREAKPOINTS=stop gives it to the filter).
#include <windows.h>
#include <stdio.h>
static volatile int vectored_seen, filter_seen;
static LONG CALLBACK vectored(EXCEPTION_POINTERS *p) {
    if (p->ExceptionRecord->ExceptionCode != EXCEPTION_BREAKPOINT) return EXCEPTION_CONTINUE_SEARCH;
    if ((void *)p->ContextRecord->Rip != p->ExceptionRecord->ExceptionAddress) return EXCEPTION_CONTINUE_SEARCH;
    vectored_seen++;
    p->ContextRecord->Rip++;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static LONG WINAPI filter(EXCEPTION_POINTERS *p) {
    if (p->ExceptionRecord->ExceptionCode != EXCEPTION_BREAKPOINT) return EXCEPTION_CONTINUE_SEARCH;
    filter_seen++;
    p->ContextRecord->Rip++;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static LONG CALLBACK stubborn(EXCEPTION_POINTERS *p) { return EXCEPTION_CONTINUE_EXECUTION; }
__attribute__((noinline)) static double work(double x, int n) {
    double acc = x;
    for (int i = 0; i < n; i++) { acc = acc * 1.5 + i; __debugbreak(); acc -= 0.25; }
    return acc;
}
int main(void) {
    double expect = 2.0; for (int i = 0; i < 3; i++) expect = expect * 1.5 + i - 0.25;
    void *h = AddVectoredExceptionHandler(1, vectored);
    double got = work(2.0, 3);
    printf("vectored: %d breakpoints handled, result %s\n", vectored_seen, got == expect ? "intact" : "WRONG");
    RemoveVectoredExceptionHandler(h);
    SetUnhandledExceptionFilter(filter);
    got = work(2.0, 3);
    printf("filter: %d breakpoints given to it, result %s (stepped over)\n", filter_seen, got == expect ? "intact" : "WRONG");
    SetUnhandledExceptionFilter(0);
    h = AddVectoredExceptionHandler(1, stubborn);
    __debugbreak();
    printf("stubborn handler: stepped over\n");
    int ok = vectored_seen == 3 && filter_seen == 0 && got == expect;
    printf(ok ? "BREAKPOINT TEST PASSED\n" : "BREAKPOINT TEST FAILED\n");
    return !ok;
}
