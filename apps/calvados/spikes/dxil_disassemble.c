// Disassembles a DXIL container to text with DXC (D3DMetal's own libdxcompiler.dylib), to
// see what a translation holds (e.g. `grep -a "mul i64\|binaryWithTwoOuts"`; the text may
// hold NUL bytes, so grep with -a). Build (x86-64, like the library):
//   clang -arch x86_64 -o dxil_disassemble dxil_disassemble.c
// Run: dxil_disassemble <D3DMetal.framework>/Versions/A/Resources/libdxcompiler.dylib <shader.dxil>
// DXC's objects here have the plain COM method order (a third argument shifts it, default 0).
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
typedef struct { uint32_t a; uint16_t b, c; uint8_t d[8]; } GUID;
static const GUID CLSID_DxcCompiler = {0x73e22d93, 0xe6ce, 0x47f3, {0xb5, 0xbf, 0xf0, 0x66, 0x4f, 0x39, 0xc1, 0xb0}};
static const GUID IID_IDxcCompiler = {0x8c210bf3, 0x011f, 0x4422, {0x8d, 0x70, 0x6f, 0x9a, 0xcb, 0x8d, 0xb6, 0x17}};
static const GUID CLSID_DxcLibrary = {0x6245d6af, 0x66e0, 0x48fd, {0x80, 0xb4, 0x4d, 0x27, 0x17, 0x96, 0x74, 0x8c}};
static const GUID IID_IDxcLibrary = {0xe5204dc7, 0xd18c, 0x4c3c, {0xbd, 0xfb, 0x85, 0x16, 0x73, 0x98, 0x0f, 0xe7}};
typedef long (*create_fn)(const GUID *, const GUID *, void **);
static void *slot(void *obj, int i) { return (*(void ***)obj)[i]; }
int main(int argc, char **argv) {
    int shift = argc > 3 ? atoi(argv[3]) : 0;
    void *lib = dlopen(argv[1], RTLD_NOW);
    if (!lib) { printf("%s\n", dlerror()); return 2; }
    create_fn create = (create_fn)dlsym(lib, "DxcCreateInstance");
    FILE *f = fopen(argv[2], "rb"); fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
    char *buf = malloc(n); fread(buf, 1, n, f); fclose(f);
    void *library = 0, *compiler = 0;
    if (create(&CLSID_DxcLibrary, &IID_IDxcLibrary, &library) < 0 || create(&CLSID_DxcCompiler, &IID_IDxcCompiler, &compiler) < 0) { printf("no DXC objects\n"); return 2; }
    // IDxcLibrary: SetMalloc, CreateBlobFromBlob, CreateBlobFromFile, CreateBlobWithEncodingFromPinned
    long (*pinned)(void *, const void *, uint32_t, uint32_t, void **) = slot(library, 3 + shift + 3);
    void *blob = 0;
    long hr = pinned(library, buf, (uint32_t)n, 0, &blob);
    if (hr < 0 || !blob) { printf("blob hr=%lx\n", hr); return 2; }
    // IDxcCompiler: Compile, Preprocess, Disassemble
    long (*dis)(void *, void *, void **) = slot(compiler, 3 + shift + 2);
    void *text = 0;
    hr = dis(compiler, blob, &text);
    if (hr < 0 || !text) { printf("disassemble hr=%lx\n", hr); return 2; }
    const char *(*ptr)(void *) = slot(text, 3 + shift);
    size_t (*size)(void *) = slot(text, 3 + shift + 1);
    fwrite(ptr(text), 1, size(text), stdout);
    return 0;
}
