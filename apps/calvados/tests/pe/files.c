// Calvados check: the Win32 file API (wide forms, as titles call it) and the CRT's.
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <wchar.h>
static int failed;
#define CHECK(c, what) do { int _ok = (c); printf("  %s %s\n", _ok ? "ok  " : "FAIL", what); if (!_ok) failed++; } while (0)
int main(void) {
    CreateDirectoryW(L"calvados-test-dir", 0);
    CHECK(GetFileAttributesW(L"calvados-test-dir") & FILE_ATTRIBUTE_DIRECTORY, "CreateDirectory");
    HANDLE h = CreateFileA("calvados-test-dir\\a.bin", GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    CHECK(h != INVALID_HANDLE_VALUE, "CreateFile CREATE_ALWAYS");
    DWORD n = 0; CHECK(WriteFile(h, "hello world", 11, &n, 0) && n == 11, "WriteFile");
    LARGE_INTEGER size; CHECK(GetFileSizeEx(h, &size) && size.QuadPart == 11, "GetFileSizeEx");
    CHECK(SetFilePointer(h, 6, 0, FILE_BEGIN) == 6, "SetFilePointer");
    char buf[16] = {0}; CHECK(ReadFile(h, buf, 5, &n, 0) && n == 5 && !memcmp(buf, "world", 5), "ReadFile after a seek");
    CloseHandle(h);
    CHECK(CreateFileA("calvados-test-dir\\a.bin", GENERIC_READ, 0, 0, CREATE_NEW, 0, 0) == INVALID_HANDLE_VALUE && GetLastError() == ERROR_FILE_EXISTS, "CREATE_NEW refuses an existing file");
    WIN32_FIND_DATAW fd; HANDLE f = FindFirstFileW(L"calvados-test-dir\\*.bin", &fd);
    CHECK(f != INVALID_HANDLE_VALUE && !wcscmp(fd.cFileName, L"a.bin"), "FindFirstFile"); FindClose(f);
    FILE *c = fopen("calvados-test-dir/b.txt", "w"); fprintf(c, "line %d\n", 42); fclose(c);
    c = fopen("calvados-test-dir/b.txt", "r"); char line[32] = {0}; fgets(line, sizeof line, c); fclose(c); int v = atoi(line + 5);
    CHECK(v == 42, "fopen/fprintf/fgets");
    CHECK(DeleteFileW(L"calvados-test-dir\\a.bin") && DeleteFileW(L"calvados-test-dir\\b.txt"), "DeleteFile");
    CHECK(RemoveDirectoryW(L"calvados-test-dir"), "RemoveDirectory");
    CHECK(GetFileAttributesW(L"calvados-test-dir") == INVALID_FILE_ATTRIBUTES, "gone");
    printf(failed ? "FILE TEST FAILED\n" : "FILE TEST PASSED\n");
    return failed;
}
