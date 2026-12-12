// D3DMetal's D3DCompile works in-process once its DXC library is preloaded by path
// (Calvados' gpu/d3dmetal.rs preload_dxc). Build: clang -arch x86_64 -o c d3dmetal_d3dcompile.c;
// run: arch -x86_64 ./c <...>/D3DMetal.framework

#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <stdint.h>
#define MS __attribute__((ms_abi))
typedef long (MS *compile_fn)(const void *, size_t, const char *, const void *, void *, const char *, const char *, unsigned, unsigned, void **, void **);
int main(int argc, char **argv) {
    char res[2048];
    snprintf(res, sizeof res, "%s/Versions/A/Resources/libdxcompiler.dylib", argv[1]);
    printf("preload: %s\n", dlopen(res, RTLD_NOW | RTLD_GLOBAL) ? "ok" : dlerror());
    char lib[2048];
    snprintf(lib, sizeof lib, "%s/D3DMetal", argv[1]);
    void *h = dlopen(lib, RTLD_NOW | RTLD_LOCAL);
    compile_fn compile = (compile_fn)dlsym(h, "D3DCompile");
    const char *src = "RWStructuredBuffer<uint> o : register(u0);\n[numthreads(64,1,1)] void main(uint3 t : SV_DispatchThreadID) { o[t.x] = t.x * 2; }\n";
    void *code = 0, *errors = 0;
    long hr = compile(src, strlen(src), "test", 0, 0, "main", "cs_5_1", 0, 0, &code, &errors);
    size_t size = 0;
    if (code) { void **vt = *(void ***)code; size = ((size_t (MS *)(void *))vt[4])(code); }
    printf("D3DCompile cs_5_1: hr=0x%08lx, %zu bytes of bytecode\n", hr & 0xffffffff, size);
    printf(hr >= 0 && size > 0 ? "D3DCOMPILE TEST PASSED\n" : "D3DCOMPILE TEST FAILED\n");
    return hr < 0;
}
