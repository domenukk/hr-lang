//! Shared OASIS VirtIO 1.2 GPU wire protocol, Gallium/Virgl3D command constants,
//! and capability-isolated Ring-3 GPU syscall ABI (`#![no_std]` SSOT).

use core::mem::size_of;

// ─── VirtIO 1.0+ Modern PCI Identification & Capability Constants ────────────

/// Red Hat / OASIS VirtIO PCI vendor ID (`0x1AF4`).
pub const VIRTIO_PCI_VENDOR_ID: u16 = 0x1AF4;
/// Modern VirtIO-GPU PCI device ID (`0x1050`).
pub const VIRTIO_PCI_DEVICE_ID_GPU: u16 = 0x1050;
/// PCI capability ID for vendor-specific capabilities (`0x09`).
pub const VIRTIO_PCI_CAP_ID_VENDOR: u8 = 0x09;

/// VirtIO PCI capability type: common configuration registers.
pub const VIRTIO_PCI_CAP_COMMON_CFG: u8 = 1;
/// VirtIO PCI capability type: virtqueue notification doorbell region.
pub const VIRTIO_PCI_CAP_NOTIFY_CFG: u8 = 2;
/// VirtIO PCI capability type: interrupt status register region.
pub const VIRTIO_PCI_CAP_ISR_CFG: u8 = 3;
/// VirtIO PCI capability type: device-specific configuration region.
pub const VIRTIO_PCI_CAP_DEVICE_CFG: u8 = 4;
/// VirtIO PCI capability type: PCI configuration access window.
pub const VIRTIO_PCI_CAP_PCI_CFG: u8 = 5;
/// VirtIO PCI capability type: host-visible shared memory region.
pub const VIRTIO_PCI_CAP_SHARED_MEMORY_CFG: u8 = 8;

/// Standard PCI configuration space offset: Vendor ID / Device ID (`0x00`).
pub const PCI_REG_VENDOR_DEVICE: u8 = 0x00;
/// Standard PCI configuration space offset: Command / Status register (`0x04`).
pub const PCI_REG_COMMAND_STATUS: u8 = 0x04;
/// Standard PCI configuration space offset: Class Code / Revision ID (`0x08`).
pub const PCI_REG_CLASS_REV: u8 = 0x08;
/// Standard PCI configuration space offset: Header Type (`0x0C`).
pub const PCI_REG_HEADER_TYPE: u8 = 0x0C;
/// Standard PCI configuration space offset: Base Address Register 0 (`0x10`).
pub const PCI_REG_BAR0: u8 = 0x10;
/// Standard PCI configuration space offset: Capabilities List Pointer (`0x34`).
pub const PCI_REG_CAP_PTR: u8 = 0x34;

/// PCI Command bit enabling MMIO BAR decoding.
pub const PCI_CMD_MEMORY_SPACE: u16 = 1 << 1;
/// PCI Command bit enabling bus-master DMA.
pub const PCI_CMD_BUS_MASTER: u16 = 1 << 2;
/// PCI Status bit indicating a capabilities linked list is present.
pub const PCI_STATUS_CAP_LIST: u16 = 1 << 4;

/// VirtIO device status bit: guest OS recognized the device.
pub const VIRTIO_STATUS_ACKNOWLEDGE: u8 = 1;
/// VirtIO device status bit: guest OS loaded a matching driver.
pub const VIRTIO_STATUS_DRIVER: u8 = 2;
/// VirtIO device status bit: driver initialization complete and queues ready.
pub const VIRTIO_STATUS_DRIVER_OK: u8 = 4;
/// VirtIO device status bit: negotiated feature bits accepted.
pub const VIRTIO_STATUS_FEATURES_OK: u8 = 8;
/// VirtIO device status bit: device encountered an unrecoverable error and needs reset.
pub const VIRTIO_STATUS_DEVICE_NEEDS_RESET: u8 = 64;
/// VirtIO device status bit: driver abandoned the device due to fatal error.
pub const VIRTIO_STATUS_FAILED: u8 = 128;

/// VirtIO 1.0+ compliance feature bit index (`VIRTIO_F_VERSION_1`, bit 32).
pub const VIRTIO_F_VERSION_1_BIT: u32 = 32;
/// High-word mask for `VIRTIO_F_VERSION_1` (word 1, bit 0).
pub const VIRTIO_F_VERSION_1_HI: u32 = 1 << 0;

/// VirtIO-GPU feature bit: Virgl 3D rendering commands supported.
pub const VIRTIO_GPU_F_VIRGL: u64 = 1 << 0;
/// VirtIO-GPU feature bit: EDID display metadata queries supported.
pub const VIRTIO_GPU_F_EDID: u64 = 1 << 1;
/// VirtIO-GPU feature bit: cross-device resource UUID assignment supported.
pub const VIRTIO_GPU_F_RESOURCE_UUID: u64 = 1 << 2;
/// VirtIO-GPU feature bit: host-visible blob resources supported.
pub const VIRTIO_GPU_F_RESOURCE_BLOB: u64 = 1 << 3;
/// VirtIO-GPU feature bit: multi-capset context initialization (`context_init`) supported.
pub const VIRTIO_GPU_F_CONTEXT_INIT: u64 = 1 << 4;

/// Split virtqueue descriptor flag: buffer continues via `next` index.
pub const VIRTQ_DESC_F_NEXT: u16 = 1;
/// Split virtqueue descriptor flag: buffer is device-writable (vs. read-only).
pub const VIRTQ_DESC_F_WRITE: u16 = 2;
/// Split virtqueue descriptor flag: buffer contains an indirect descriptor table.
pub const VIRTQ_DESC_F_INDIRECT: u16 = 4;

/// VirtIO-GPU control virtqueue index (`0`).
pub const VIRTIO_GPU_QUEUE_CONTROL: u16 = 0;
/// VirtIO-GPU hardware cursor virtqueue index (`1`).
pub const VIRTIO_GPU_QUEUE_CURSOR: u16 = 1;

// ─── VirtIO-GPU Control & Cursor Command / Response Opcodes ──────────────────

/// Undefined / zero VirtIO-GPU opcode sentinel.
pub const VIRTIO_GPU_UNDEFINED: u32 = 0;

/// 2D command: query enabled scanouts and display geometry.
pub const VIRTIO_GPU_CMD_GET_DISPLAY_INFO: u32 = 0x0100;
/// 2D command: create a 2D pixel resource.
pub const VIRTIO_GPU_CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
/// 2D command: release a resource reference.
pub const VIRTIO_GPU_CMD_RESOURCE_UNREF: u32 = 0x0102;
/// 2D command: bind a resource rectangle to a display scanout.
pub const VIRTIO_GPU_CMD_SET_SCANOUT: u32 = 0x0103;
/// 2D command: flush a resource sub-rectangle to the host display.
pub const VIRTIO_GPU_CMD_RESOURCE_FLUSH: u32 = 0x0104;
/// 2D command: copy guest backing pages into a host 2D resource.
pub const VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
/// 2D command: attach guest scatter-gather backing memory to a resource.
pub const VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;
/// 2D command: detach guest backing memory from a resource.
pub const VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING: u32 = 0x0107;
/// Control command: query supported 3D capset metadata by index.
pub const VIRTIO_GPU_CMD_GET_CAPSET_INFO: u32 = 0x0108;
/// Control command: fetch binary capability descriptor for a capset.
pub const VIRTIO_GPU_CMD_GET_CAPSET: u32 = 0x0109;
/// Control command: fetch EDID block for a scanout.
pub const VIRTIO_GPU_CMD_GET_EDID: u32 = 0x010A;
/// Control command: assign a cross-device UUID to a resource.
pub const VIRTIO_GPU_CMD_RESOURCE_ASSIGN_UUID: u32 = 0x010B;
/// Blob command: create a host/guest blob resource.
pub const VIRTIO_GPU_CMD_RESOURCE_CREATE_BLOB: u32 = 0x010C;
/// Blob command: configure a blob resource as a scanout surface.
pub const VIRTIO_GPU_CMD_SET_SCANOUT_BLOB: u32 = 0x010D;

/// 3D command: create a rendering context.
pub const VIRTIO_GPU_CMD_CTX_CREATE: u32 = 0x0200;
/// 3D command: destroy a rendering context.
pub const VIRTIO_GPU_CMD_CTX_DESTROY: u32 = 0x0201;
/// 3D command: attach a resource to a rendering context.
pub const VIRTIO_GPU_CMD_CTX_ATTACH_RESOURCE: u32 = 0x0202;
/// 3D command: detach a resource from a rendering context.
pub const VIRTIO_GPU_CMD_CTX_DETACH_RESOURCE: u32 = 0x0203;
/// 3D command: allocate a 3D Gallium/Virgl resource.
pub const VIRTIO_GPU_CMD_RESOURCE_CREATE_3D: u32 = 0x0204;
/// 3D command: transfer a 3D box from guest memory to host resource.
pub const VIRTIO_GPU_CMD_TRANSFER_TO_HOST_3D: u32 = 0x0205;
/// 3D command: transfer a 3D box from host resource to guest memory.
pub const VIRTIO_GPU_CMD_TRANSFER_FROM_HOST_3D: u32 = 0x0206;
/// 3D command: submit an encoded Virgl/Venus command stream.
pub const VIRTIO_GPU_CMD_SUBMIT_3D: u32 = 0x0207;
/// 3D command: map a host-visible blob resource into the PCI SHM aperture.
pub const VIRTIO_GPU_CMD_RESOURCE_MAP_BLOB: u32 = 0x0208;
/// 3D command: unmap a blob resource from the PCI SHM aperture.
pub const VIRTIO_GPU_CMD_RESOURCE_UNMAP_BLOB: u32 = 0x0209;

/// Cursor command: update hardware cursor bitmap and hotspot.
pub const VIRTIO_GPU_CMD_UPDATE_CURSOR: u32 = 0x0300;
/// Cursor command: move hardware cursor coordinates.
pub const VIRTIO_GPU_CMD_MOVE_CURSOR: u32 = 0x0301;

/// Success response with no trailing payload.
pub const VIRTIO_GPU_RESP_OK_NODATA: u32 = 0x1100;
/// Success response carrying [`VirtioGpuRespDisplayInfo`].
pub const VIRTIO_GPU_RESP_OK_DISPLAY_INFO: u32 = 0x1101;
/// Success response carrying [`VirtioGpuRespCapsetInfo`].
pub const VIRTIO_GPU_RESP_OK_CAPSET_INFO: u32 = 0x1102;
/// Success response carrying raw capset capability bytes.
pub const VIRTIO_GPU_RESP_OK_CAPSET: u32 = 0x1103;
/// Success response carrying EDID payload.
pub const VIRTIO_GPU_RESP_OK_EDID: u32 = 0x1104;
/// Success response carrying an assigned resource UUID.
pub const VIRTIO_GPU_RESP_OK_RESOURCE_UUID: u32 = 0x1105;
/// Success response carrying blob memory-type mapping info.
pub const VIRTIO_GPU_RESP_OK_MAP_INFO: u32 = 0x1106;

/// Error response: unspecified device error.
pub const VIRTIO_GPU_RESP_ERR_UNSPEC: u32 = 0x1200;
/// Error response: host device out of memory.
pub const VIRTIO_GPU_RESP_ERR_OUT_OF_MEMORY: u32 = 0x1201;
/// Error response: invalid scanout ID.
pub const VIRTIO_GPU_RESP_ERR_INVALID_SCANOUT_ID: u32 = 0x1202;
/// Error response: invalid resource ID.
pub const VIRTIO_GPU_RESP_ERR_INVALID_RESOURCE_ID: u32 = 0x1203;
/// Error response: invalid 3D context ID.
pub const VIRTIO_GPU_RESP_ERR_INVALID_CONTEXT_ID: u32 = 0x1204;
/// Error response: invalid command parameter.
pub const VIRTIO_GPU_RESP_ERR_INVALID_PARAMETER: u32 = 0x1205;

/// Control header flag requesting a completion fence signal.
pub const VIRTIO_GPU_FLAG_FENCE: u32 = 1 << 0;
/// Control header flag indicating `ring_idx` selects a context fence timeline.
pub const VIRTIO_GPU_FLAG_INFO_RING_IDX: u32 = 1 << 1;

/// Maximum scanout descriptors returned in [`VirtioGpuRespDisplayInfo`].
pub const VIRTIO_GPU_MAX_SCANOUTS: usize = 16;
/// Config-space event bit signaling display mode or hotplug changes.
pub const VIRTIO_GPU_EVENT_DISPLAY: u32 = 1 << 0;
/// 3D resource flag indicating top-left `Y=0` origin.
pub const VIRTIO_GPU_RESOURCE_FLAG_Y_0_TOP: u32 = 1 << 0;
/// Low-byte mask extracting the capset ID from `context_init`.
pub const VIRTIO_GPU_CONTEXT_INIT_CAPSET_ID_MASK: u32 = 0x0000_00FF;
/// PCI shared memory region ID for host-visible GPU blob mappings.
pub const VIRTIO_GPU_SHM_ID_HOST_VISIBLE: u8 = 1;

/// Capset ID: Gallium Virgl v1.
pub const VIRTIO_GPU_CAPSET_VIRGL: u32 = 1;
/// Capset ID: Gallium Virgl v2.
pub const VIRTIO_GPU_CAPSET_VIRGL2: u32 = 2;
/// Capset ID: Android gfxstream.
pub const VIRTIO_GPU_CAPSET_GFXSTREAM: u32 = 3;
/// Capset ID: Vulkan Venus protocol.
pub const VIRTIO_GPU_CAPSET_VENUS: u32 = 4;
/// Capset ID: cross-domain Wayland/DMA-BUF bridge.
pub const VIRTIO_GPU_CAPSET_CROSS_DOMAIN: u32 = 5;
/// Capset ID: DRM native context forwarding.
pub const VIRTIO_GPU_CAPSET_DRM: u32 = 6;

/// Blob backing memory class: guest RAM only.
pub const VIRTIO_GPU_BLOB_MEM_GUEST: u32 = 0x0001;
/// Blob backing memory class: host 3D memory only.
pub const VIRTIO_GPU_BLOB_MEM_HOST3D: u32 = 0x0002;
/// Blob backing memory class: dual host 3D and guest RAM backing.
pub const VIRTIO_GPU_BLOB_MEM_HOST3D_GUEST: u32 = 0x0003;
/// Blob usage flag: host-visible CPU mapping permitted.
pub const VIRTIO_GPU_BLOB_FLAG_USE_MAPPABLE: u32 = 0x0001;
/// Blob usage flag: shareable across contexts.
pub const VIRTIO_GPU_BLOB_FLAG_USE_SHAREABLE: u32 = 0x0002;
/// Blob usage flag: exportable across VirtIO devices.
pub const VIRTIO_GPU_BLOB_FLAG_USE_CROSS_DEVICE: u32 = 0x0004;

/// Mask extracting the cacheability mode from [`VirtioGpuRespMapInfo::map_info`].
pub const VIRTIO_GPU_MAP_CACHE_MASK: u32 = 0x0F;
/// Blob mapping cache attribute: normal write-back cacheable memory.
pub const VIRTIO_GPU_MAP_CACHE_CACHED: u32 = 0x01;
/// Blob mapping cache attribute: uncached device memory.
pub const VIRTIO_GPU_MAP_CACHE_UNCACHED: u32 = 0x02;
/// Blob mapping cache attribute: write-combining memory.
pub const VIRTIO_GPU_MAP_CACHE_WC: u32 = 0x03;

/// Pixel format: 32-bit `B8G8R8A8_UNORM`.
pub const VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM: u32 = 1;
/// Pixel format: 32-bit `B8G8R8X8_UNORM`.
pub const VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM: u32 = 2;
/// Pixel format: 32-bit `A8R8G8B8_UNORM`.
pub const VIRTIO_GPU_FORMAT_A8R8G8B8_UNORM: u32 = 3;
/// Pixel format: 32-bit `X8R8G8B8_UNORM`.
pub const VIRTIO_GPU_FORMAT_X8R8G8B8_UNORM: u32 = 4;
/// Pixel format: 128-bit `R32G32B32A32_FLOAT`.
pub const VIRTIO_GPU_FORMAT_R32G32B32A32_FLOAT: u32 = 31;
/// Pixel format: 8-bit `R8_UNORM`.
pub const VIRTIO_GPU_FORMAT_R8_UNORM: u32 = 64;
/// Pixel format: 32-bit `R8G8B8A8_UNORM`.
pub const VIRTIO_GPU_FORMAT_R8G8B8A8_UNORM: u32 = 67;
/// Pixel format: 32-bit `X8B8G8R8_UNORM`.
pub const VIRTIO_GPU_FORMAT_X8B8G8R8_UNORM: u32 = 68;
/// Pixel format: 32-bit `A8B8G8R8_UNORM`.
pub const VIRTIO_GPU_FORMAT_A8B8G8R8_UNORM: u32 = 121;
/// Pixel format: 32-bit `R8G8B8X8_UNORM`.
pub const VIRTIO_GPU_FORMAT_R8G8B8X8_UNORM: u32 = 134;

// ─── Virgl3D / Gallium Command Stream Constants ──────────────────────────────

/// Gallium resource target: linear 1D buffer.
pub const PIPE_BUFFER: u32 = 0;
/// Gallium resource target: 1D texture.
pub const PIPE_TEXTURE_1D: u32 = 1;
/// Gallium resource target: 2D texture.
pub const PIPE_TEXTURE_2D: u32 = 2;
/// Gallium resource target: 3D volume texture.
pub const PIPE_TEXTURE_3D: u32 = 3;

/// Gallium clear mask: depth buffer.
pub const PIPE_CLEAR_DEPTH: u32 = 1 << 0;
/// Gallium clear mask: stencil buffer.
pub const PIPE_CLEAR_STENCIL: u32 = 1 << 1;
/// Gallium clear mask: color attachment 0.
pub const PIPE_CLEAR_COLOR0: u32 = 1 << 2;
/// Gallium clear mask: all 8 color attachments.
pub const PIPE_CLEAR_ALL_COLOR: u32 = 0xFF << 2;

/// Gallium primitive topology: point list.
pub const PIPE_PRIM_POINTS: u32 = 0;
/// Gallium primitive topology: line list.
pub const PIPE_PRIM_LINES: u32 = 1;
/// Gallium primitive topology: line strip.
pub const PIPE_PRIM_LINE_STRIP: u32 = 3;
/// Gallium primitive topology: triangle list.
pub const PIPE_PRIM_TRIANGLES: u32 = 4;
/// Gallium primitive topology: triangle strip.
pub const PIPE_PRIM_TRIANGLE_STRIP: u32 = 5;
/// Gallium primitive topology: triangle fan.
pub const PIPE_PRIM_TRIANGLE_FAN: u32 = 6;

/// Gallium color write mask enabling R, G, B, and A channels.
pub const PIPE_MASK_RGBA: u32 = 0x0F;
/// Gallium texture filter: nearest-neighbor sampling.
pub const PIPE_TEX_FILTER_NEAREST: u32 = 0;
/// Gallium texture filter: bilinear/trilinear sampling.
pub const PIPE_TEX_FILTER_LINEAR: u32 = 1;

/// Virgl resource bind flag: depth/stencil attachment.
pub const VIRGL_BIND_DEPTH_STENCIL: u32 = 1 << 0;
/// Virgl resource bind flag: color render target.
pub const VIRGL_BIND_RENDER_TARGET: u32 = 1 << 1;
/// Virgl resource bind flag: shader sampler view.
pub const VIRGL_BIND_SAMPLER_VIEW: u32 = 1 << 3;
/// Virgl resource bind flag: vertex buffer input.
pub const VIRGL_BIND_VERTEX_BUFFER: u32 = 1 << 4;
/// Virgl resource bind flag: index buffer input.
pub const VIRGL_BIND_INDEX_BUFFER: u32 = 1 << 5;
/// Virgl resource bind flag: uniform/constant buffer.
pub const VIRGL_BIND_CONSTANT_BUFFER: u32 = 1 << 6;
/// Virgl resource bind flag: display target surface.
pub const VIRGL_BIND_DISPLAY_TARGET: u32 = 1 << 7;
/// Virgl resource bind flag: hardware cursor image.
pub const VIRGL_BIND_CURSOR: u32 = 1 << 16;
/// Virgl resource bind flag: direct scanout surface.
pub const VIRGL_BIND_SCANOUT: u32 = 1 << 18;
/// Virgl resource bind flag: shared resource handle.
pub const VIRGL_BIND_SHARED: u32 = 1 << 20;
/// Virgl resource bind flag: linear pitch memory layout.
pub const VIRGL_BIND_LINEAR: u32 = 1 << 22;

/// Virgl pipeline object type: null / none.
pub const VIRGL_OBJECT_NULL: u32 = 0;
/// Virgl pipeline object type: blend state.
pub const VIRGL_OBJECT_BLEND: u32 = 1;
/// Virgl pipeline object type: rasterizer state.
pub const VIRGL_OBJECT_RASTERIZER: u32 = 2;
/// Virgl pipeline object type: depth-stencil-alpha state.
pub const VIRGL_OBJECT_DSA: u32 = 3;
/// Virgl pipeline object type: compiled TGSI/NIR shader.
pub const VIRGL_OBJECT_SHADER: u32 = 4;
/// Virgl pipeline object type: vertex input layout.
pub const VIRGL_OBJECT_VERTEX_ELEMENTS: u32 = 5;
/// Virgl pipeline object type: texture sampler view.
pub const VIRGL_OBJECT_SAMPLER_VIEW: u32 = 6;
/// Virgl pipeline object type: sampler filter/wrap state.
pub const VIRGL_OBJECT_SAMPLER_STATE: u32 = 7;
/// Virgl pipeline object type: framebuffer render surface.
pub const VIRGL_OBJECT_SURFACE: u32 = 8;

/// Virgl command opcode: no-op padding.
pub const VIRGL_CCMD_NOP: u32 = 0;
/// Virgl command opcode: create pipeline state object.
pub const VIRGL_CCMD_CREATE_OBJECT: u32 = 1;
/// Virgl command opcode: bind pipeline state object.
pub const VIRGL_CCMD_BIND_OBJECT: u32 = 2;
/// Virgl command opcode: destroy pipeline state object.
pub const VIRGL_CCMD_DESTROY_OBJECT: u32 = 3;
/// Virgl command opcode: configure viewport transform.
pub const VIRGL_CCMD_SET_VIEWPORT_STATE: u32 = 4;
/// Virgl command opcode: configure framebuffer attachments.
pub const VIRGL_CCMD_SET_FRAMEBUFFER_STATE: u32 = 5;
/// Virgl command opcode: bind vertex buffers.
pub const VIRGL_CCMD_SET_VERTEX_BUFFERS: u32 = 6;
/// Virgl command opcode: clear color/depth/stencil buffers.
pub const VIRGL_CCMD_CLEAR: u32 = 7;
/// Virgl command opcode: draw vertex buffer object.
pub const VIRGL_CCMD_DRAW_VBO: u32 = 8;
/// Virgl command opcode: inline data upload into a resource.
pub const VIRGL_CCMD_RESOURCE_INLINE_WRITE: u32 = 9;
/// Virgl command opcode: bind index buffer.
pub const VIRGL_CCMD_SET_INDEX_BUFFER: u32 = 11;
/// Virgl command opcode: bind constant buffer.
pub const VIRGL_CCMD_SET_CONSTANT_BUFFER: u32 = 12;
/// Virgl command opcode: set constant blend color.
pub const VIRGL_CCMD_SET_BLEND_COLOR: u32 = 14;
/// Virgl command opcode: set scissor clip rectangles.
pub const VIRGL_CCMD_SET_SCISSOR_STATE: u32 = 15;
/// Virgl command opcode: filtered 2D/3D surface blit.
pub const VIRGL_CCMD_BLIT: u32 = 16;
/// Virgl command opcode: raw resource region copy.
pub const VIRGL_CCMD_RESOURCE_COPY_REGION: u32 = 17;
/// Virgl command opcode: bind shader stage handle.
pub const VIRGL_CCMD_BIND_SHADER: u32 = 31;

/// Virgl shader stage: vertex shader.
pub const VIRGL_SHADER_VERTEX: u32 = 0;
/// Virgl shader stage: fragment shader.
pub const VIRGL_SHADER_FRAGMENT: u32 = 1;
/// Virgl shader stage: compute shader.
pub const VIRGL_SHADER_COMPUTE: u32 = 5;

/// Encodes a Virgl3D command stream header dword (`VIRGL_CMD0(cmd, obj, len)`).
#[inline]
pub const fn virgl_cmd0(cmd: u32, obj: u32, payload_dwords: u32) -> u32 {
    (cmd & 0xFF) | ((obj & 0xFF) << 8) | ((payload_dwords & 0xFFFF) << 16)
}

// ─── OASIS VirtIO 1.2 GPU Wire Structures (`#[repr(C)]`) ─────────────────────

/// Common 24-byte OASIS VirtIO-GPU control and response header.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuCtrlHdr {
    pub cmd_type: u32,
    pub flags: u32,
    pub fence_id: u64,
    pub ctx_id: u32,
    pub ring_idx: u8,
    pub padding: [u8; 3],
}

impl VirtioGpuCtrlHdr {
    /// Constructs a control header for `cmd_type` with context `0` and no fence.
    #[inline]
    pub const fn new(cmd_type: u32) -> Self {
        Self {
            cmd_type,
            flags: 0,
            fence_id: 0,
            ctx_id: 0,
            ring_idx: 0,
            padding: [0; 3],
        }
    }

    /// Constructs a control header targeting 3D context `ctx_id`.
    #[inline]
    pub const fn with_ctx(cmd_type: u32, ctx_id: u32) -> Self {
        Self {
            cmd_type,
            flags: 0,
            fence_id: 0,
            ctx_id,
            ring_idx: 0,
            padding: [0; 3],
        }
    }

    /// Enables [`VIRTIO_GPU_FLAG_FENCE`] and attaches `fence_id` to this header.
    #[inline]
    pub const fn with_fence(mut self, fence_id: u64) -> Self {
        self.flags |= VIRTIO_GPU_FLAG_FENCE;
        self.fence_id = fence_id;
        self
    }
}

/// 2D rectangle descriptor (`x, y, width, height`) in VirtIO-GPU wire commands.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// 3D box volume descriptor (`x, y, z, w, h, d`) for 3D resource transfers.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuBox {
    pub x: u32,
    pub y: u32,
    pub z: u32,
    pub w: u32,
    pub h: u32,
    pub d: u32,
}

/// Hardware cursor scanout and `(x, y)` position wire structure.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuCursorPos {
    pub scanout_id: u32,
    pub x: u32,
    pub y: u32,
    pub padding: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_UPDATE_CURSOR` and `VIRTIO_GPU_CMD_MOVE_CURSOR`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuUpdateCursor {
    pub hdr: VirtioGpuCtrlHdr,
    pub pos: VirtioGpuCursorPos,
    pub resource_id: u32,
    pub hot_x: u32,
    pub hot_y: u32,
    pub padding: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_CREATE_2D`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceCreate2d {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_UNREF`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceUnref {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub padding: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_SET_SCANOUT`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuSetScanout {
    pub hdr: VirtioGpuCtrlHdr,
    pub r: VirtioGpuRect,
    pub scanout_id: u32,
    pub resource_id: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_FLUSH`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceFlush {
    pub hdr: VirtioGpuCtrlHdr,
    pub r: VirtioGpuRect,
    pub resource_id: u32,
    pub padding: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuTransferToHost2d {
    pub hdr: VirtioGpuCtrlHdr,
    pub r: VirtioGpuRect,
    pub offset: u64,
    pub resource_id: u32,
    pub padding: u32,
}

/// Scatter-gather physical backing memory entry for `RESOURCE_ATTACH_BACKING`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuMemEntry {
    pub addr: u64,
    pub length: u32,
    pub padding: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceAttachBacking {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub nr_entries: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceDetachBacking {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub padding: u32,
}

/// Single scanout mode entry inside [`VirtioGpuRespDisplayInfo`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuDisplayOne {
    pub r: VirtioGpuRect,
    pub enabled: u32,
    pub flags: u32,
}

/// Wire response for `VIRTIO_GPU_CMD_GET_DISPLAY_INFO`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuRespDisplayInfo {
    pub hdr: VirtioGpuCtrlHdr,
    pub pmodes: [VirtioGpuDisplayOne; VIRTIO_GPU_MAX_SCANOUTS],
}

/// Wire request for `VIRTIO_GPU_CMD_GET_CAPSET_INFO`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuGetCapsetInfo {
    pub hdr: VirtioGpuCtrlHdr,
    pub capset_index: u32,
    pub padding: u32,
}

/// Wire response for `VIRTIO_GPU_CMD_GET_CAPSET_INFO`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuRespCapsetInfo {
    pub hdr: VirtioGpuCtrlHdr,
    pub capset_id: u32,
    pub capset_max_version: u32,
    pub capset_max_size: u32,
    pub padding: u32,
}

/// Wire request for `VIRTIO_GPU_CMD_GET_CAPSET`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuGetCapset {
    pub hdr: VirtioGpuCtrlHdr,
    pub capset_id: u32,
    pub capset_version: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_CTX_CREATE`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtioGpuCtxCreate {
    pub hdr: VirtioGpuCtrlHdr,
    pub nlen: u32,
    pub context_init: u32,
    pub debug_name: [u8; 64],
}

impl Default for VirtioGpuCtxCreate {
    fn default() -> Self {
        Self {
            hdr: VirtioGpuCtrlHdr::default(),
            nlen: 0,
            context_init: 0,
            debug_name: [0; 64],
        }
    }
}

/// Wire payload for `VIRTIO_GPU_CMD_CTX_DESTROY`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuCtxDestroy {
    pub hdr: VirtioGpuCtrlHdr,
}

/// Wire payload for `CTX_ATTACH_RESOURCE` and `CTX_DETACH_RESOURCE`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuCtxResource {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub padding: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_CREATE_3D`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceCreate3d {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub target: u32,
    pub format: u32,
    pub bind: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub array_size: u32,
    pub last_level: u32,
    pub nr_samples: u32,
    pub flags: u32,
    pub padding: u32,
}

/// Wire payload for `TRANSFER_TO_HOST_3D` and `TRANSFER_FROM_HOST_3D`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuTransferHost3d {
    pub hdr: VirtioGpuCtrlHdr,
    pub r#box: VirtioGpuBox,
    pub offset: u64,
    pub resource_id: u32,
    pub level: u32,
    pub stride: u32,
    pub layer_stride: u32,
}

/// Wire payload prefix for `VIRTIO_GPU_CMD_SUBMIT_3D`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuCmdSubmit {
    pub hdr: VirtioGpuCtrlHdr,
    pub size: u32,
    pub padding: u32,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_CREATE_BLOB`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceCreateBlob {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub blob_mem: u32,
    pub blob_flags: u32,
    pub nr_entries: u32,
    pub blob_id: u64,
    pub size: u64,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_MAP_BLOB`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceMapBlob {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub padding: u32,
    pub offset: u64,
}

/// Wire payload for `VIRTIO_GPU_CMD_RESOURCE_UNMAP_BLOB`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuResourceUnmapBlob {
    pub hdr: VirtioGpuCtrlHdr,
    pub resource_id: u32,
    pub padding: u32,
}

/// Wire response for `VIRTIO_GPU_CMD_RESOURCE_MAP_BLOB` (`VIRTIO_GPU_RESP_OK_MAP_INFO`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuRespMapInfo {
    pub hdr: VirtioGpuCtrlHdr,
    pub map_info: u32,
    pub padding: u32,
}

/// VirtIO-GPU PCI device-specific configuration space layout.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VirtioGpuConfig {
    pub events_read: u32,
    pub events_clear: u32,
    pub num_scanouts: u32,
    pub num_capsets: u32,
}

// Compile-time OASIS VirtIO 1.2 wire layout checks.
const _: () = {
    assert!(size_of::<VirtioGpuCtrlHdr>() == 24);
    assert!(size_of::<VirtioGpuRect>() == 16);
    assert!(size_of::<VirtioGpuBox>() == 24);
    assert!(size_of::<VirtioGpuCursorPos>() == 16);
    assert!(size_of::<VirtioGpuUpdateCursor>() == 56);
    assert!(size_of::<VirtioGpuResourceCreate2d>() == 40);
    assert!(size_of::<VirtioGpuResourceUnref>() == 32);
    assert!(size_of::<VirtioGpuSetScanout>() == 48);
    assert!(size_of::<VirtioGpuResourceFlush>() == 48);
    assert!(size_of::<VirtioGpuTransferToHost2d>() == 56);
    assert!(size_of::<VirtioGpuMemEntry>() == 16);
    assert!(size_of::<VirtioGpuResourceAttachBacking>() == 32);
    assert!(size_of::<VirtioGpuResourceDetachBacking>() == 32);
    assert!(size_of::<VirtioGpuDisplayOne>() == 24);
    assert!(size_of::<VirtioGpuRespDisplayInfo>() == 408);
    assert!(size_of::<VirtioGpuGetCapsetInfo>() == 32);
    assert!(size_of::<VirtioGpuRespCapsetInfo>() == 40);
    assert!(size_of::<VirtioGpuGetCapset>() == 32);
    assert!(size_of::<VirtioGpuCtxCreate>() == 96);
    assert!(size_of::<VirtioGpuCtxDestroy>() == 24);
    assert!(size_of::<VirtioGpuCtxResource>() == 32);
    assert!(size_of::<VirtioGpuResourceCreate3d>() == 72);
    assert!(size_of::<VirtioGpuTransferHost3d>() == 72);
    assert!(size_of::<VirtioGpuCmdSubmit>() == 32);
    assert!(size_of::<VirtioGpuResourceCreateBlob>() == 56);
    assert!(size_of::<VirtioGpuResourceMapBlob>() == 40);
    assert!(size_of::<VirtioGpuResourceUnmapBlob>() == 32);
    assert!(size_of::<VirtioGpuRespMapInfo>() == 32);
    assert!(size_of::<VirtioGpuConfig>() == 16);
};

// ─── Reserved Kernel Double-Buffered Scanout Geometry ────────────────────────

/// Physical base of the 16 MiB VirtIO-GPU DMA scanout aperture (`[0xBF00_0000, 0xC000_0000)`).
pub const MEM_VIRTIO_GPU_FB_BASE: usize = 0xBF00_0000;
/// Total size of the reserved VirtIO-GPU DMA scanout aperture (`16 MiB`).
pub const MEM_VIRTIO_GPU_FB_SIZE: usize = 16 * 1024 * 1024;
/// Per-buffer stride for double-buffered scanouts (`8 MiB`, fits `1920x1080x4 = 8,294,400 B`).
pub const MEM_VIRTIO_GPU_FB_BUFFER_STRIDE: usize = 8 * 1024 * 1024;

// ─── Ring-3 Microkernel GPU Syscall ABI (`HROS_SYS_GPU_*`) ───────────────────

/// Discriminant for active display/GPU backend reported to Ring-3 & Servo.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuBackendKind {
    /// No active graphical display backend.
    #[default]
    None = 0,
    /// Bochs/QEMU VBE linear framebuffer (`BGA`).
    BochsVga = 1,
    /// QEMU `ramfb` fw_cfg framebuffer.
    Ramfb = 2,
    /// VirtIO-GPU 2D scanout without 3D acceleration.
    VirtioGpu2d = 3,
    /// VirtIO-GPU with Gallium Virgl 3D acceleration.
    VirtioGpuVirgl = 4,
    /// VirtIO-GPU with Vulkan Venus 3D acceleration.
    VirtioGpuVenus = 5,
}

impl GpuBackendKind {
    /// Decodes a raw ABI discriminant into [`GpuBackendKind`], defaulting unknown values to `None`.
    #[inline]
    pub const fn from_u32(val: u32) -> Self {
        match val {
            1 => Self::BochsVga,
            2 => Self::Ramfb,
            3 => Self::VirtioGpu2d,
            4 => Self::VirtioGpuVirgl,
            5 => Self::VirtioGpuVenus,
            _ => Self::None,
        }
    }

    /// Returns `true` if the active backend is any VirtIO-GPU variant (2D, Virgl, or Venus).
    #[inline]
    pub const fn is_virtio(self) -> bool {
        matches!(
            self,
            Self::VirtioGpu2d | Self::VirtioGpuVirgl | Self::VirtioGpuVenus
        )
    }

    /// Returns `true` if the active backend supports 3D command submission (Virgl or Venus).
    #[inline]
    pub const fn has_3d(self) -> bool {
        matches!(self, Self::VirtioGpuVirgl | Self::VirtioGpuVenus)
    }
}

/// Resource kind for [`Ring3GpuImportVmoReq::kind`]: 2D scanout/texture resource.
pub const GPU_RESOURCE_KIND_2D: u32 = 1;
/// Resource kind for [`Ring3GpuImportVmoReq::kind`]: 3D Virgl/Gallium resource.
pub const GPU_RESOURCE_KIND_3D: u32 = 2;
/// Resource kind for [`Ring3GpuImportVmoReq::kind`]: VirtIO-GPU blob resource.
pub const GPU_RESOURCE_KIND_BLOB: u32 = 3;

/// Operation code for [`Ring3GpuSubmitReq::op`]: flush a 2D dirty rectangle.
pub const GPU_SUBMIT_OP_2D_FLUSH: u32 = 1;
/// Operation code for [`Ring3GpuSubmitReq::op`]: submit a 3D command buffer.
pub const GPU_SUBMIT_OP_3D_CMD: u32 = 2;
/// Operation code for [`Ring3GpuSubmitReq::op`]: swap active scanout buffer.
pub const GPU_SUBMIT_OP_PAGE_FLIP: u32 = 3;
/// Operation code for [`Ring3GpuSubmitReq::op`]: upload cursor bitmap/hotspot.
pub const GPU_SUBMIT_OP_CURSOR_UPDATE: u32 = 4;
/// Operation code for [`Ring3GpuSubmitReq::op`]: move hardware cursor position.
pub const GPU_SUBMIT_OP_CURSOR_MOVE: u32 = 5;

/// Transfer direction for [`Ring3GpuTransferReq::direction`]: guest memory to host GPU.
pub const GPU_TRANSFER_TO_HOST: u32 = 1;
/// Transfer direction for [`Ring3GpuTransferReq::direction`]: host GPU to guest memory.
pub const GPU_TRANSFER_FROM_HOST: u32 = 2;

/// Object kind for [`Ring3GpuDestroyReq::kind`]: 3D rendering context.
pub const GPU_DESTROY_KIND_CONTEXT: u32 = 1;
/// Object kind for [`Ring3GpuDestroyReq::kind`]: GPU resource handle.
pub const GPU_DESTROY_KIND_RESOURCE: u32 = 2;

/// Maximum 3D command stream payload size in bytes per `HROS_SYS_GPU_SUBMIT` call (`64 KiB`).
pub const MAX_RING3_GPU_CMD_BYTES: usize = 64 * 1024;
/// Maximum capset descriptor buffer size in bytes (`4 KiB`).
pub const MAX_RING3_GPU_CAPSET_BYTES: usize = 4096;
/// Maximum byte length of a single user-pinned GPU resource (`16 MiB`).
pub const MAX_RING3_GPU_RESOURCE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum byte length of a single host-backed `VIRTIO_GPU_BLOB_MEM_HOST3D` SHM blob (`128 MiB`).
pub const MAX_RING3_GPU_BLOB_BYTES: usize = 128 * 1024 * 1024;
/// Maximum 4 KiB scatter-gather pages per user-pinned GPU resource (`4,096`).
pub const MAX_RING3_GPU_SG_PAGES: usize = MAX_RING3_GPU_RESOURCE_BYTES / 4096;
/// Maximum debug context name length in bytes (`64`).
pub const MAX_RING3_GPU_DEBUG_NAME_BYTES: usize = 64;

/// GPU hardware capabilities returned by `HROS_SYS_GPU_INFO` (never exposes PCI BAR/MMIO PAs).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuInfo {
    pub backend: u32,
    pub width: u32,
    pub height: u32,
    pub num_scanouts: u32,
    pub num_capsets: u32,
    pub max_cmd_bytes: u32,
    pub features: u64,
    pub capset_mask: u64,
    pub last_completed_fence: u64,
    pub active_scanout_res_id: u32,
    pub double_buffered: u32,
}

/// Request descriptor for `HROS_SYS_GPU_CREATE_CTX`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ring3GpuCtxReq {
    pub capset_id: u32,
    pub flags: u32,
    pub name_len: u32,
    pub out_ctx_id: u32,
    pub debug_name: [u8; MAX_RING3_GPU_DEBUG_NAME_BYTES],
}

impl Default for Ring3GpuCtxReq {
    fn default() -> Self {
        Self {
            capset_id: 0,
            flags: 0,
            name_len: 0,
            out_ctx_id: 0,
            debug_name: [0; MAX_RING3_GPU_DEBUG_NAME_BYTES],
        }
    }
}

/// Request descriptor for `HROS_SYS_GPU_IMPORT_VMO`.
///
/// Maps and pins a `PTE_USER`-verified scatter-gather user buffer (`user_ptr..user_ptr+byte_len`)
/// into a per-PID owned VirtIO-GPU 2D, 3D, or blob resource without exposing physical addresses.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuImportVmoReq {
    pub kind: u32,
    pub ctx_id: u32,
    pub target: u32,
    pub format: u32,
    pub bind: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub array_size: u32,
    pub last_level: u32,
    pub nr_samples: u32,
    pub flags: u32,
    pub user_ptr: u64,
    pub byte_len: u64,
    pub blob_mem: u32,
    pub blob_flags: u32,
    pub blob_id: u64,
    pub out_res_id: u32,
    pub reserved: u32,
}

/// Request descriptor for `HROS_SYS_GPU_SUBMIT`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuSubmitReq {
    pub op: u32,
    pub ctx_id: u32,
    pub resource_id: u32,
    pub scanout_id: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub cmd_ptr: u64,
    pub cmd_len: u32,
    pub flags: u32,
    pub out_fence_id: u64,
}

/// Request descriptor for `HROS_SYS_GPU_TRANSFER`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuTransferReq {
    pub direction: u32,
    pub ctx_id: u32,
    pub resource_id: u32,
    pub level: u32,
    pub stride: u32,
    pub layer_stride: u32,
    pub x: u32,
    pub y: u32,
    pub z: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub offset: u64,
    pub out_fence_id: u64,
}

/// Request descriptor for `HROS_SYS_GPU_CAPSET`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuCapsetReq {
    pub capset_index: u32,
    pub capset_id: u32,
    pub capset_version: u32,
    pub max_size: u32,
    pub out_ptr: u64,
    pub out_cap: u32,
    pub out_written: u32,
}

/// Request descriptor for `HROS_SYS_GPU_DESTROY`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuDestroyReq {
    pub kind: u32,
    pub id: u32,
}

/// Dirty-rectangle descriptor optionally encoded in extended presentation calls.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3FbDirtyPresentReq {
    pub src_ptr: u64,
    pub src_pitch: i64,
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

/// Request descriptor for `HROS_SYS_GPU_MAP_BLOB`.
///
/// Maps an owned `VIRTIO_GPU_BLOB_MEM_HOST3D` blob resource into the VirtIO-GPU PCI SHM BAR and
/// exposes it into a Ring-3 `PTE_USER | PTE_WRITABLE | PTE_NX` VMA without leaking physical BAR addresses.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuMapBlobReq {
    pub resource_id: u32,
    pub out_map_info: u32,
    pub out_user_va: u64,
    pub out_byte_len: u64,
}

/// Request descriptor for `HROS_SYS_GPU_UNMAP_BLOB`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3GpuUnmapBlobReq {
    pub resource_id: u32,
    pub reserved: u32,
}
