// The picture of a photo (photo-file.h): the title's own one, in its full size, before the interface's plane, the counter, the panels, the notice and the pointer
// come over it, and never a made one. The bridge includes this once, behind hdr.h.
//
// It is the next picture the title shows, not the last one: the last one's texture may be drawn on again already, and a title that draws its interface into the
// picture takes it away before it asks. It is drawn once more into 8 bits by the program of the usual picture, or for HDR by the one that fits PQ codes to
// white (hdr_small), so every format the title can show makes a right photo. That and a copy to shared memory go behind the present's own work, in the same
// order. Metal 3 does both: with Metal 4 this one picture goes the way that every picture goes while the F10 menu or the counter is there.
#include "photo-file.h"

// Under submit_lock, behind the present's own passes.
static void ph_picture(id<MTLCommandBuffer> commands, id<MTLTexture> plane)
{
    struct ph_file *f = ph_begin();
    if (!f) return;
    const NSUInteger w = plane.width, h = plane.height, row = w * 4;
    id<MTLRenderPipelineState> pipe = hdr_small(present_pipeline);
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm width:w height:h mipmapped:NO];
    d.usage = MTLTextureUsageRenderTarget;
    d.storageMode = MTLStorageModePrivate;
    d.hazardTrackingMode = MTLHazardTrackingModeTracked;
    id<MTLTexture> photo = pipe ? [device newTextureWithDescriptor:d] : nil;
    id<MTLBuffer> out = photo ? [device newBufferWithLength:row * h options:MTLResourceStorageModeShared | MTLResourceHazardTrackingModeTracked] : nil;
    if (!out) { ph_read(f, PH_BROKEN); return; }
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    pass.colorAttachments[0].texture = photo;
    pass.colorAttachments[0].loadAction = MTLLoadActionDontCare;
    pass.colorAttachments[0].storeAction = MTLStoreActionStore;
    id<MTLRenderCommandEncoder> encoder = [commands renderCommandEncoderWithDescriptor:pass];
    [encoder waitForFence:fence beforeStages:MTLRenderStageFragment];
    [encoder setRenderPipelineState:pipe];
    if (hdr_now.on) [encoder setFragmentBuffer:hdr_tables offset:hdr_table_at() atIndex:0];
    [encoder setFragmentTexture:plane atIndex:0];
    [encoder drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    [encoder updateFence:fence afterStages:MTLRenderStageFragment];
    [encoder endEncoding];
    id<MTLBlitCommandEncoder> blit = [commands blitCommandEncoder];
    [blit copyFromTexture:photo sourceSlice:0 sourceLevel:0 sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(w, h, 1)
                 toBuffer:out destinationOffset:0 destinationBytesPerRow:row destinationBytesPerImage:row * h];
    [blit endEncoding];
    fprintf(stderr, "winmac_metal: photo: of a picture of %lux%lu in format %lu%s\n", (unsigned long)w, (unsigned long)h, (unsigned long)plane.pixelFormat,
            hdr_now.on && hdr_now.scene ? ", HDR, fitted to white" : "");
    [commands addCompletedHandler:^(id<MTLCommandBuffer> done) { WM_X86_ORDER
        if (!ph_read(f, done.status == MTLCommandBufferStatusCompleted ? PH_GOOD : PH_BROKEN)) return;
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{ WM_X86_ORDER
            @autoreleasepool { ph_store(f, out.contents, w, h, row); }
        });
    }];
}
