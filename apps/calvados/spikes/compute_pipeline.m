// Builds a compute pipeline from a metallib (from metal_ir_convert.c / D3DMetal's converter):
// checks that Apple's compiler takes a mesh program in the compute form of the mesh fallback
// (larp_shader::emit::translate_mesh_as_compute).
// clang -arch x86_64 -fobjc-arc -framework Metal -framework Foundation -o compute_pipeline compute_pipeline.m
// compute_pipeline <program.metallib>: prints MADE or Metal's error.
#import <Metal/Metal.h>
#import <Foundation/Foundation.h>
int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 2) { fprintf(stderr, "usage: %s program.metallib\n", argv[0]); return 2; }
        id<MTLDevice> d = MTLCreateSystemDefaultDevice();
        NSError *e = nil;
        NSData *data = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:argv[1]]];
        dispatch_data_t dd = dispatch_data_create(data.bytes, data.length, nil, DISPATCH_DATA_DESTRUCTOR_DEFAULT);
        id<MTLLibrary> lib = [d newLibraryWithData:dd error:&e];
        if (!lib) { printf("library: %s\n", e.localizedDescription.UTF8String); return 2; }
        id<MTLFunction> f = [lib newFunctionWithName:lib.functionNames.firstObject];
        id ps = [d newComputePipelineStateWithFunction:f error:&e];
        printf("%s\n", ps ? "MADE" : e.localizedDescription.UTF8String);
        return ps ? 0 : 1;
    }
}
