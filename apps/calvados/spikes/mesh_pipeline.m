// Builds a mesh render pipeline from two metallibs (from metal_ir_convert.c / D3DMetal's converter) as
// D3DMetal does, to reproduce Apple's compiler crashes offline (XPC_ERROR_CONNECTION_INTERRUPTED).
// clang -arch x86_64 -fobjc-arc -framework Metal -framework Foundation -o mesh_pipeline mesh_pipeline.m
// MESH_MAX=128 sets maxTotalThreadsPerMeshThreadgroup; MESH_SIMD=1 sets
// meshThreadgroupSizeIsMultipleOfThreadExecutionWidth.
// meshpso <mesh.metallib> <frag.metallib>: makes a mesh render pipeline as D3DMetal would.
// VERTEX=1: the first is a vertex program (the mesh fallback's fetch program): a plain one.
#import <Metal/Metal.h>
#import <Foundation/Foundation.h>
static id<MTLFunction> fn(id<MTLDevice> d, const char *p) {
    NSError *e = nil;
    NSData *data = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:p]];
    dispatch_data_t dd = dispatch_data_create(data.bytes, data.length, nil, DISPATCH_DATA_DESTRUCTOR_DEFAULT);
    id<MTLLibrary> lib = [d newLibraryWithData:dd error:&e];
    if (!lib) { printf("library %s: %s\n", p, e.localizedDescription.UTF8String); exit(2); }
    return [lib newFunctionWithName:lib.functionNames.firstObject];
}
int main(int argc, char **argv) {
    @autoreleasepool {
        id<MTLDevice> d = MTLCreateSystemDefaultDevice();
        if (getenv("VERTEX")) {
            MTLRenderPipelineDescriptor *r = [MTLRenderPipelineDescriptor new];
            r.vertexFunction = fn(d, argv[1]);
            r.fragmentFunction = fn(d, argv[2]);
            r.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
            r.depthAttachmentPixelFormat = MTLPixelFormatDepth32Float;
            NSError *e = nil;
            id ps = [d newRenderPipelineStateWithDescriptor:r error:&e];
            printf("%s\n", ps ? "MADE" : e.localizedDescription.UTF8String);
            return ps ? 0 : 1;
        }
        MTLMeshRenderPipelineDescriptor *m = [MTLMeshRenderPipelineDescriptor new];
        m.meshFunction = fn(d, argv[1]);
        m.fragmentFunction = fn(d, argv[2]);
        m.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
        m.depthAttachmentPixelFormat = MTLPixelFormatDepth32Float;
        if (getenv("MESH_MAX")) m.maxTotalThreadsPerMeshThreadgroup = atoi(getenv("MESH_MAX"));
        if (getenv("MESH_SIMD")) m.meshThreadgroupSizeIsMultipleOfThreadExecutionWidth = YES;
        NSError *e = nil;
        id ps = [d newRenderPipelineStateWithMeshDescriptor:m options:0 reflection:nil error:&e];
        printf("%s\n", ps ? "MADE" : e.localizedDescription.UTF8String);
        return ps ? 0 : 1;
    }
}
