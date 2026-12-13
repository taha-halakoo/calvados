// Converts a DXIL container to Metal IR with D3DMetal's own converter
// (libmetalirconverter, metal-shaderconverter), as D3DMetal does when it makes a
// pipeline. A shader the converter cannot take aborts this process, as it does
// the title's. Build (x86-64, like the library):
//   clang -arch x86_64 -o metal_ir_convert metal_ir_convert.c -ldl
// Run: metal_ir_convert shader.dxil [path to libmetalirconverter.dylib] [out.metallib]
// With out.metallib it writes the Metal library (for mesh_pipeline.m).
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef void *(*Create)(void);
typedef void *(*FromDxil)(const uint8_t *, size_t, int);
typedef void *(*CompileAndLink)(void *, const char *, const void *, void **);
typedef uint32_t (*ErrorCode)(void *);
typedef int (*ObjectType)(void *);
typedef void (*Destroy)(void *);
typedef const char *(*Payload)(void *);
typedef int (*Stage)(void *);
typedef int (*GetLib)(void *, int, void *);
typedef size_t (*LibSize)(void *);
typedef size_t (*LibBytes)(void *, uint8_t *);

static const char *DEFAULT =
    "/Applications/Game Porting Toolkit.app/Contents/Resources/wine/lib/external/"
    "D3DMetal.framework/Versions/A/Resources/libmetalirconverter.dylib";

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s shader.dxil [libmetalirconverter.dylib]\n", argv[0]);
        return 2;
    }
    FILE *f = fopen(argv[1], "rb");
    if (!f) { perror(argv[1]); return 2; }
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *dxil = malloc(n);
    if (fread(dxil, 1, n, f) != (size_t)n) { perror("read"); return 2; }
    fclose(f);
    void *lib = dlopen(argc > 2 ? argv[2] : DEFAULT, RTLD_NOW);
    if (!lib) { fprintf(stderr, "%s\n", dlerror()); return 2; }
    Create create = (Create)dlsym(lib, "IRCompilerCreate");
    FromDxil from_dxil = (FromDxil)dlsym(lib, "IRObjectCreateFromDXIL");
    CompileAndLink compile = (CompileAndLink)dlsym(lib, "IRCompilerAllocCompileAndLink");
    ErrorCode error_code = (ErrorCode)dlsym(lib, "IRErrorGetCode");
    ObjectType object_type = (ObjectType)dlsym(lib, "IRObjectGetType");
    Destroy destroy_object = (Destroy)dlsym(lib, "IRObjectDestroy");
    Destroy destroy_compiler = (Destroy)dlsym(lib, "IRCompilerDestroy");
    if (!create || !from_dxil || !compile || !error_code || !object_type) {
        fprintf(stderr, "converter API missing\n");
        return 2;
    }
    void *compiler = create();
    void *input = from_dxil(dxil, (size_t)n, 0 /* IRBytecodeOwnershipNone */);
    if (!input) { printf("CONVERT FAILED: not a DXIL container\n"); return 1; }
    void *error = NULL;
    void *out = compile(compiler, NULL, input, &error);
    if (!out) {
        Payload payload = (Payload)dlsym(lib, "IRErrorGetPayload");
        uint32_t code = error ? error_code(error) : 0;
        const char *why = error && payload && code == 7 ? payload(error) : NULL;
        printf("CONVERT FAILED code %u %s\n", code, why ? why : "");
        return 1;
    }
    if (argc > 3) {
        Stage stage = (Stage)dlsym(lib, "IRObjectGetMetalIRShaderStage");
        void *(*lib_create)(void) = (void *(*)(void))dlsym(lib, "IRMetalLibBinaryCreate");
        GetLib get = (GetLib)dlsym(lib, "IRObjectGetMetalLibBinary");
        LibSize size = (LibSize)dlsym(lib, "IRMetalLibGetBytecodeSize");
        LibBytes bytes = (LibBytes)dlsym(lib, "IRMetalLibGetBytecode");
        void *bin = lib_create();
        if (!get(out, stage(out), bin)) { printf("CONVERT FAILED: no metallib\n"); return 1; }
        size_t m = size(bin);
        uint8_t *b = malloc(m);
        bytes(bin, b);
        FILE *o = fopen(argv[3], "wb");
        if (!o || fwrite(b, 1, m, o) != m) { perror(argv[3]); return 2; }
        fclose(o);
    }
    printf("CONVERTED: %ld bytes of DXIL to Metal IR (object type %d)\n", n, object_type(out));
    destroy_object(out);
    destroy_object(input);
    destroy_compiler(compiler);
    return 0;
}
