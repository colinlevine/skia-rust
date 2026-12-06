//! Safe Rust implementation of `src/gpu/vk/VulkanInterface.cpp` (proc loading plan
//! & version/extension validation rules).
//!
//! All API-version promotion rules, extension-suffix selection (`KHR`/`EXT`/`ANDROID`),
//! proc scope classification (`Global`/`Instance`/`Device`), and validation checks
//! live in safe Rust; the thin C++ bridge only executes `getProc` and stores C
//! function pointers into `VulkanInterface::fFunctions`.

use crate::extensions::VulkanExtensions;
use crate::vk_types::{
    VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME, VK_API_VERSION_1_2, VK_API_VERSION_1_3,
    VK_API_VERSION_1_4, VK_EXT_DEVICE_FAULT_EXT_NAME, VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_NAME,
    VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_NAME, VK_EXT_HOST_IMAGE_COPY_EXT_NAME,
    VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_NAME, VK_KHR_CREATE_RENDERPASS_2_EXT_NAME,
};

/// Scope for `VulkanGetProc(name, instance, device)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VkProcScope {
    /// Pass `(VK_NULL_HANDLE, VK_NULL_HANDLE)`.
    Global = 0,
    /// Pass `(instance, VK_NULL_HANDLE)`.
    Instance = 1,
    /// Pass `(VK_NULL_HANDLE, device)`.
    Device = 2,
}

/// Extension presence flags relevant to `VulkanInterface` proc acquisition and validation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VkInterfaceExtFlags {
    pub has_create_renderpass2: bool,
    pub has_extended_dynamic_state: bool,
    pub has_extended_dynamic_state2: bool,
    pub has_vertex_input_dynamic_state: bool,
    pub has_device_fault: bool,
    pub has_host_image_copy: bool,
    pub has_android_ahb_v2: bool,
}

impl VkInterfaceExtFlags {
    /// Populates flags by querying a [`VulkanExtensions`] table with exact min spec versions.
    pub fn from_extensions(ext: &VulkanExtensions) -> Self {
        Self {
            has_create_renderpass2: ext.has_extension(VK_KHR_CREATE_RENDERPASS_2_EXT_NAME, 1),
            has_extended_dynamic_state: ext.has_extension(VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_NAME, 1),
            has_extended_dynamic_state2: ext
                .has_extension(VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_NAME, 1),
            has_vertex_input_dynamic_state: ext
                .has_extension(VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_NAME, 1),
            has_device_fault: ext.has_extension(VK_EXT_DEVICE_FAULT_EXT_NAME, 1),
            has_host_image_copy: ext.has_extension(VK_EXT_HOST_IMAGE_COPY_EXT_NAME, 1),
            has_android_ahb_v2: ext.has_extension(VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME, 2),
        }
    }
}

/// Every function pointer slot in `skgpu::VulkanInterface::Functions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum VkProcSlot {
    // Global/Loader Procs (0..3)
    CreateInstance = 0,
    EnumerateInstanceExtensionProperties = 1,
    EnumerateInstanceLayerProperties = 2,

    // Instance Procs (3..16)
    EnumeratePhysicalDevices = 3,
    GetPhysicalDeviceFeatures = 4,
    GetPhysicalDeviceFormatProperties = 5,
    GetPhysicalDeviceImageFormatProperties = 6,
    GetPhysicalDeviceProperties = 7,
    GetPhysicalDeviceQueueFamilyProperties = 8,
    GetPhysicalDeviceMemoryProperties = 9,
    GetPhysicalDeviceSparseImageFormatProperties = 10,
    DestroyInstance = 11,
    CreateDevice = 12,
    DestroyDevice = 13,
    EnumerateDeviceExtensionProperties = 14,
    EnumerateDeviceLayerProperties = 15,

    // Core 1.0 Device Procs (16..135)
    GetDeviceQueue = 16,
    QueueSubmit = 17,
    QueueWaitIdle = 18,
    DeviceWaitIdle = 19,
    AllocateMemory = 20,
    FreeMemory = 21,
    MapMemory = 22,
    UnmapMemory = 23,
    FlushMappedMemoryRanges = 24,
    InvalidateMappedMemoryRanges = 25,
    GetDeviceMemoryCommitment = 26,
    BindBufferMemory = 27,
    BindImageMemory = 28,
    GetBufferMemoryRequirements = 29,
    GetImageMemoryRequirements = 30,
    GetImageSparseMemoryRequirements = 31,
    QueueBindSparse = 32,
    CreateFence = 33,
    DestroyFence = 34,
    ResetFences = 35,
    GetFenceStatus = 36,
    WaitForFences = 37,
    CreateSemaphore = 38,
    DestroySemaphore = 39,
    CreateEvent = 40,
    DestroyEvent = 41,
    GetEventStatus = 42,
    SetEvent = 43,
    ResetEvent = 44,
    CreateQueryPool = 45,
    DestroyQueryPool = 46,
    GetQueryPoolResults = 47,
    CreateBuffer = 48,
    DestroyBuffer = 49,
    CreateBufferView = 50,
    DestroyBufferView = 51,
    CreateImage = 52,
    DestroyImage = 53,
    GetImageSubresourceLayout = 54,
    CreateImageView = 55,
    DestroyImageView = 56,
    CreateShaderModule = 57,
    DestroyShaderModule = 58,
    CreatePipelineCache = 59,
    DestroyPipelineCache = 60,
    GetPipelineCacheData = 61,
    MergePipelineCaches = 62,
    CreateGraphicsPipelines = 63,
    CreateComputePipelines = 64,
    DestroyPipeline = 65,
    CreatePipelineLayout = 66,
    DestroyPipelineLayout = 67,
    CreateSampler = 68,
    DestroySampler = 69,
    CreateDescriptorSetLayout = 70,
    DestroyDescriptorSetLayout = 71,
    CreateDescriptorPool = 72,
    DestroyDescriptorPool = 73,
    ResetDescriptorPool = 74,
    AllocateDescriptorSets = 75,
    FreeDescriptorSets = 76,
    UpdateDescriptorSets = 77,
    CreateFramebuffer = 78,
    DestroyFramebuffer = 79,
    CreateRenderPass = 80,
    DestroyRenderPass = 81,
    GetRenderAreaGranularity = 82,
    CreateCommandPool = 83,
    DestroyCommandPool = 84,
    ResetCommandPool = 85,
    AllocateCommandBuffers = 86,
    FreeCommandBuffers = 87,
    BeginCommandBuffer = 88,
    EndCommandBuffer = 89,
    ResetCommandBuffer = 90,
    CmdBindPipeline = 91,
    CmdSetViewport = 92,
    CmdSetScissor = 93,
    CmdSetLineWidth = 94,
    CmdSetDepthBias = 95,
    CmdSetBlendConstants = 96,
    CmdSetDepthBounds = 97,
    CmdSetStencilCompareMask = 98,
    CmdSetStencilWriteMask = 99,
    CmdSetStencilReference = 100,
    CmdBindDescriptorSets = 101,
    CmdBindIndexBuffer = 102,
    CmdBindVertexBuffers = 103,
    CmdDraw = 104,
    CmdDrawIndexed = 105,
    CmdDrawIndirect = 106,
    CmdDrawIndexedIndirect = 107,
    CmdDispatch = 108,
    CmdDispatchIndirect = 109,
    CmdCopyBuffer = 110,
    CmdCopyImage = 111,
    CmdBlitImage = 112,
    CmdCopyBufferToImage = 113,
    CmdCopyImageToBuffer = 114,
    CmdUpdateBuffer = 115,
    CmdFillBuffer = 116,
    CmdClearColorImage = 117,
    CmdClearDepthStencilImage = 118,
    CmdClearAttachments = 119,
    CmdResolveImage = 120,
    CmdSetEvent = 121,
    CmdResetEvent = 122,
    CmdWaitEvents = 123,
    CmdPipelineBarrier = 124,
    CmdBeginQuery = 125,
    CmdEndQuery = 126,
    CmdResetQueryPool = 127,
    CmdWriteTimestamp = 128,
    CmdCopyQueryPoolResults = 129,
    CmdPushConstants = 130,
    CmdBeginRenderPass = 131,
    CmdNextSubpass = 132,
    CmdEndRenderPass = 133,
    CmdExecuteCommands = 134,

    // Promoted to Vulkan 1.1 (always required) (135..152)
    GetPhysicalDeviceFeatures2 = 135,
    GetPhysicalDeviceProperties2 = 136,
    GetPhysicalDeviceFormatProperties2 = 137,
    GetPhysicalDeviceImageFormatProperties2 = 138,
    GetPhysicalDeviceQueueFamilyProperties2 = 139,
    GetPhysicalDeviceMemoryProperties2 = 140,
    GetPhysicalDeviceSparseImageFormatProperties2 = 141,
    GetImageMemoryRequirements2 = 142,
    GetBufferMemoryRequirements2 = 143,
    GetImageSparseMemoryRequirements2 = 144,
    BindBufferMemory2 = 145,
    BindImageMemory2 = 146,
    TrimCommandPool = 147,
    GetDescriptorSetLayoutSupport = 148,
    GetPhysicalDeviceExternalBufferProperties = 149,
    CreateSamplerYcbcrConversion = 150,
    DestroySamplerYcbcrConversion = 151,

    // Conditional: VK_KHR_create_renderpass2 or Vulkan 1.2 (152)
    CreateRenderPass2 = 152,

    // Conditional: VK_EXT_extended_dynamic_state or Vulkan 1.3 (153..165)
    CmdBindVertexBuffers2 = 153,
    CmdSetCullMode = 154,
    CmdSetDepthBoundsTestEnable = 155,
    CmdSetDepthCompareOp = 156,
    CmdSetDepthTestEnable = 157,
    CmdSetDepthWriteEnable = 158,
    CmdSetFrontFace = 159,
    CmdSetPrimitiveTopology = 160,
    CmdSetScissorWithCount = 161,
    CmdSetStencilOp = 162,
    CmdSetStencilTestEnable = 163,
    CmdSetViewportWithCount = 164,

    // Conditional: VK_EXT_extended_dynamic_state2 or Vulkan 1.3 (165..168)
    CmdSetDepthBiasEnable = 165,
    CmdSetPrimitiveRestartEnable = 166,
    CmdSetRasterizerDiscardEnable = 167,

    // Conditional: VK_EXT_vertex_input_dynamic_state (168)
    CmdSetVertexInput = 168,

    // Conditional: VK_EXT_device_fault (169)
    GetDeviceFaultInfo = 169,

    // Conditional: VK_EXT_host_image_copy or Vulkan 1.4 (170..172)
    TransitionImageLayout = 170,
    CopyMemoryToImage = 171,

    // Conditional (Android): VK_ANDROID_external_memory_android_hardware_buffer (172..174)
    GetAndroidHardwareBufferProperties = 172,
    GetMemoryAndroidHardwareBuffer = 173,
}

/// Total number of function pointer slots in `VulkanInterface::Functions`.
pub const VK_PROC_SLOT_COUNT: usize = 174;

impl VkProcSlot {
    /// Returns the exact 0-based pointer index of this function inside C++
    /// `skgpu::VulkanInterface::Functions`.
    #[inline]
    pub const fn functions_field_index(self) -> usize {
        slot_to_functions_index(self as usize)
    }
}

/// Maps a [`VkProcSlot`] discriminant (`0..174`) to its exact pointer index in
/// C++ `skgpu::VulkanInterface::Functions`.
#[inline]
pub const fn slot_to_functions_index(slot: usize) -> usize {
    match slot {
        0 => 0,     // CreateInstance
        1 => 11,    // EnumerateInstanceExtensionProperties
        2 => 13,    // EnumerateInstanceLayerProperties
        3..=9 => slot - 1, // EnumeratePhysicalDevices .. GetPhysicalDeviceMemoryProperties (2..=8)
        10 => 31,   // GetPhysicalDeviceSparseImageFormatProperties
        11 => 1,    // DestroyInstance
        12 => 9,    // CreateDevice
        13 => 10,   // DestroyDevice
        14 => 12,   // EnumerateDeviceExtensionProperties
        15 => 14,   // EnumerateDeviceLayerProperties
        16..=31 => slot - 1, // GetDeviceQueue .. GetImageSparseMemoryRequirements (15..=30)
        32..=146 => slot,    // QueueBindSparse .. BindImageMemory2
        147 => 148, // TrimCommandPool
        148 => 149, // GetDescriptorSetLayoutSupport
        149 => 150, // GetPhysicalDeviceExternalBufferProperties
        150 => 167, // CreateSamplerYcbcrConversion
        151 => 168, // DestroySamplerYcbcrConversion
        152 => 147, // CreateRenderPass2
        153..=168 => slot - 2, // CmdBindVertexBuffers2 .. CmdSetVertexInput (151..=166)
        _ => slot,  // GetDeviceFaultInfo .. GetMemoryAndroidHardwareBuffer (169..=173)
    }
}

/// A single proc load instruction generated by Rust for the C++ bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkProcRequest {
    pub slot: VkProcSlot,
    pub name_cstr: &'static [u8],
    pub scope: VkProcScope,
}

impl VkProcRequest {
    #[inline]
    pub const fn new(slot: VkProcSlot, name_cstr: &'static [u8], scope: VkProcScope) -> Self {
        Self {
            slot,
            name_cstr,
            scope,
        }
    }

    #[inline]
    pub fn name(&self) -> &'static str {
        let bytes = &self.name_cstr[..self.name_cstr.len() - 1];
        core::str::from_utf8(bytes).unwrap_or("")
    }
}

/// Core 1.0 + 1.1 procs always acquired by `VulkanInterface::VulkanInterface`.
const ALWAYS_REQUIRED_PROCS: [VkProcRequest; 152] = [
    // Global/Loader Procs
    VkProcRequest::new(VkProcSlot::CreateInstance, b"vkCreateInstance\0", VkProcScope::Global),
    VkProcRequest::new(
        VkProcSlot::EnumerateInstanceExtensionProperties,
        b"vkEnumerateInstanceExtensionProperties\0",
        VkProcScope::Global,
    ),
    VkProcRequest::new(
        VkProcSlot::EnumerateInstanceLayerProperties,
        b"vkEnumerateInstanceLayerProperties\0",
        VkProcScope::Global,
    ),
    // Instance Procs
    VkProcRequest::new(
        VkProcSlot::EnumeratePhysicalDevices,
        b"vkEnumeratePhysicalDevices\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceFeatures,
        b"vkGetPhysicalDeviceFeatures\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceFormatProperties,
        b"vkGetPhysicalDeviceFormatProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceImageFormatProperties,
        b"vkGetPhysicalDeviceImageFormatProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceProperties,
        b"vkGetPhysicalDeviceProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceQueueFamilyProperties,
        b"vkGetPhysicalDeviceQueueFamilyProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceMemoryProperties,
        b"vkGetPhysicalDeviceMemoryProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceSparseImageFormatProperties,
        b"vkGetPhysicalDeviceSparseImageFormatProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyInstance,
        b"vkDestroyInstance\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(VkProcSlot::CreateDevice, b"vkCreateDevice\0", VkProcScope::Instance),
    VkProcRequest::new(
        VkProcSlot::DestroyDevice,
        b"vkDestroyDevice\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::EnumerateDeviceExtensionProperties,
        b"vkEnumerateDeviceExtensionProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::EnumerateDeviceLayerProperties,
        b"vkEnumerateDeviceLayerProperties\0",
        VkProcScope::Instance,
    ),
    // Device Procs (Vulkan 1.0)
    VkProcRequest::new(VkProcSlot::GetDeviceQueue, b"vkGetDeviceQueue\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::QueueSubmit, b"vkQueueSubmit\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::QueueWaitIdle, b"vkQueueWaitIdle\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::DeviceWaitIdle, b"vkDeviceWaitIdle\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::AllocateMemory, b"vkAllocateMemory\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::FreeMemory, b"vkFreeMemory\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::MapMemory, b"vkMapMemory\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::UnmapMemory, b"vkUnmapMemory\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::FlushMappedMemoryRanges,
        b"vkFlushMappedMemoryRanges\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::InvalidateMappedMemoryRanges,
        b"vkInvalidateMappedMemoryRanges\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetDeviceMemoryCommitment,
        b"vkGetDeviceMemoryCommitment\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::BindBufferMemory,
        b"vkBindBufferMemory\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::BindImageMemory, b"vkBindImageMemory\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::GetBufferMemoryRequirements,
        b"vkGetBufferMemoryRequirements\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetImageMemoryRequirements,
        b"vkGetImageMemoryRequirements\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetImageSparseMemoryRequirements,
        b"vkGetImageSparseMemoryRequirements\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::QueueBindSparse, b"vkQueueBindSparse\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CreateFence, b"vkCreateFence\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::DestroyFence, b"vkDestroyFence\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::ResetFences, b"vkResetFences\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::GetFenceStatus, b"vkGetFenceStatus\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::WaitForFences, b"vkWaitForFences\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CreateSemaphore,
        b"vkCreateSemaphore\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroySemaphore,
        b"vkDestroySemaphore\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CreateEvent, b"vkCreateEvent\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::DestroyEvent, b"vkDestroyEvent\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::GetEventStatus, b"vkGetEventStatus\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::SetEvent, b"vkSetEvent\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::ResetEvent, b"vkResetEvent\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CreateQueryPool, b"vkCreateQueryPool\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::DestroyQueryPool,
        b"vkDestroyQueryPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetQueryPoolResults,
        b"vkGetQueryPoolResults\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CreateBuffer, b"vkCreateBuffer\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::DestroyBuffer, b"vkDestroyBuffer\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CreateBufferView,
        b"vkCreateBufferView\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyBufferView,
        b"vkDestroyBufferView\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CreateImage, b"vkCreateImage\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::DestroyImage, b"vkDestroyImage\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::GetImageSubresourceLayout,
        b"vkGetImageSubresourceLayout\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CreateImageView, b"vkCreateImageView\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::DestroyImageView,
        b"vkDestroyImageView\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateShaderModule,
        b"vkCreateShaderModule\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyShaderModule,
        b"vkDestroyShaderModule\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreatePipelineCache,
        b"vkCreatePipelineCache\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyPipelineCache,
        b"vkDestroyPipelineCache\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPipelineCacheData,
        b"vkGetPipelineCacheData\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::MergePipelineCaches,
        b"vkMergePipelineCaches\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateGraphicsPipelines,
        b"vkCreateGraphicsPipelines\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateComputePipelines,
        b"vkCreateComputePipelines\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::DestroyPipeline, b"vkDestroyPipeline\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CreatePipelineLayout,
        b"vkCreatePipelineLayout\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyPipelineLayout,
        b"vkDestroyPipelineLayout\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CreateSampler, b"vkCreateSampler\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::DestroySampler, b"vkDestroySampler\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CreateDescriptorSetLayout,
        b"vkCreateDescriptorSetLayout\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyDescriptorSetLayout,
        b"vkDestroyDescriptorSetLayout\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateDescriptorPool,
        b"vkCreateDescriptorPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyDescriptorPool,
        b"vkDestroyDescriptorPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::ResetDescriptorPool,
        b"vkResetDescriptorPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::AllocateDescriptorSets,
        b"vkAllocateDescriptorSets\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::FreeDescriptorSets,
        b"vkFreeDescriptorSets\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::UpdateDescriptorSets,
        b"vkUpdateDescriptorSets\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateFramebuffer,
        b"vkCreateFramebuffer\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyFramebuffer,
        b"vkDestroyFramebuffer\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateRenderPass,
        b"vkCreateRenderPass\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyRenderPass,
        b"vkDestroyRenderPass\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetRenderAreaGranularity,
        b"vkGetRenderAreaGranularity\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateCommandPool,
        b"vkCreateCommandPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroyCommandPool,
        b"vkDestroyCommandPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::ResetCommandPool,
        b"vkResetCommandPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::AllocateCommandBuffers,
        b"vkAllocateCommandBuffers\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::FreeCommandBuffers,
        b"vkFreeCommandBuffers\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::BeginCommandBuffer,
        b"vkBeginCommandBuffer\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::EndCommandBuffer,
        b"vkEndCommandBuffer\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::ResetCommandBuffer,
        b"vkResetCommandBuffer\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdBindPipeline, b"vkCmdBindPipeline\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdSetViewport, b"vkCmdSetViewport\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdSetScissor, b"vkCmdSetScissor\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdSetLineWidth, b"vkCmdSetLineWidth\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdSetDepthBias, b"vkCmdSetDepthBias\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdSetBlendConstants,
        b"vkCmdSetBlendConstants\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthBounds,
        b"vkCmdSetDepthBounds\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetStencilCompareMask,
        b"vkCmdSetStencilCompareMask\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetStencilWriteMask,
        b"vkCmdSetStencilWriteMask\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetStencilReference,
        b"vkCmdSetStencilReference\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdBindDescriptorSets,
        b"vkCmdBindDescriptorSets\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdBindIndexBuffer,
        b"vkCmdBindIndexBuffer\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdBindVertexBuffers,
        b"vkCmdBindVertexBuffers\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdDraw, b"vkCmdDraw\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdDrawIndexed, b"vkCmdDrawIndexed\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdDrawIndirect, b"vkCmdDrawIndirect\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdDrawIndexedIndirect,
        b"vkCmdDrawIndexedIndirect\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdDispatch, b"vkCmdDispatch\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdDispatchIndirect,
        b"vkCmdDispatchIndirect\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdCopyBuffer, b"vkCmdCopyBuffer\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdCopyImage, b"vkCmdCopyImage\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdBlitImage, b"vkCmdBlitImage\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdCopyBufferToImage,
        b"vkCmdCopyBufferToImage\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdCopyImageToBuffer,
        b"vkCmdCopyImageToBuffer\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdUpdateBuffer, b"vkCmdUpdateBuffer\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdFillBuffer, b"vkCmdFillBuffer\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdClearColorImage,
        b"vkCmdClearColorImage\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdClearDepthStencilImage,
        b"vkCmdClearDepthStencilImage\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdClearAttachments,
        b"vkCmdClearAttachments\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdResolveImage, b"vkCmdResolveImage\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdSetEvent, b"vkCmdSetEvent\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdResetEvent, b"vkCmdResetEvent\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdWaitEvents, b"vkCmdWaitEvents\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdPipelineBarrier,
        b"vkCmdPipelineBarrier\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdBeginQuery, b"vkCmdBeginQuery\0", VkProcScope::Device),
    VkProcRequest::new(VkProcSlot::CmdEndQuery, b"vkCmdEndQuery\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdResetQueryPool,
        b"vkCmdResetQueryPool\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdWriteTimestamp,
        b"vkCmdWriteTimestamp\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdCopyQueryPoolResults,
        b"vkCmdCopyQueryPoolResults\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdPushConstants,
        b"vkCmdPushConstants\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdBeginRenderPass,
        b"vkCmdBeginRenderPass\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdNextSubpass, b"vkCmdNextSubpass\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdEndRenderPass,
        b"vkCmdEndRenderPass\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdExecuteCommands,
        b"vkCmdExecuteCommands\0",
        VkProcScope::Device,
    ),
    // Promoted to Vulkan 1.1
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceFeatures2,
        b"vkGetPhysicalDeviceFeatures2\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceProperties2,
        b"vkGetPhysicalDeviceProperties2\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceFormatProperties2,
        b"vkGetPhysicalDeviceFormatProperties2\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceImageFormatProperties2,
        b"vkGetPhysicalDeviceImageFormatProperties2\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceQueueFamilyProperties2,
        b"vkGetPhysicalDeviceQueueFamilyProperties2\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceMemoryProperties2,
        b"vkGetPhysicalDeviceMemoryProperties2\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceSparseImageFormatProperties2,
        b"vkGetPhysicalDeviceSparseImageFormatProperties2\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::GetImageMemoryRequirements2,
        b"vkGetImageMemoryRequirements2\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetBufferMemoryRequirements2,
        b"vkGetBufferMemoryRequirements2\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetImageSparseMemoryRequirements2,
        b"vkGetImageSparseMemoryRequirements2\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::BindBufferMemory2,
        b"vkBindBufferMemory2\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::BindImageMemory2,
        b"vkBindImageMemory2\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::TrimCommandPool, b"vkTrimCommandPool\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::GetDescriptorSetLayoutSupport,
        b"vkGetDescriptorSetLayoutSupport\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::GetPhysicalDeviceExternalBufferProperties,
        b"vkGetPhysicalDeviceExternalBufferProperties\0",
        VkProcScope::Instance,
    ),
    VkProcRequest::new(
        VkProcSlot::CreateSamplerYcbcrConversion,
        b"vkCreateSamplerYcbcrConversion\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::DestroySamplerYcbcrConversion,
        b"vkDestroySamplerYcbcrConversion\0",
        VkProcScope::Device,
    ),
];

const EXT_DYNAMIC_STATE_CORE_PROCS: [VkProcRequest; 12] = [
    VkProcRequest::new(
        VkProcSlot::CmdBindVertexBuffers2,
        b"vkCmdBindVertexBuffers2\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(VkProcSlot::CmdSetCullMode, b"vkCmdSetCullMode\0", VkProcScope::Device),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthBoundsTestEnable,
        b"vkCmdSetDepthBoundsTestEnable\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthCompareOp,
        b"vkCmdSetDepthCompareOp\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthTestEnable,
        b"vkCmdSetDepthTestEnable\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthWriteEnable,
        b"vkCmdSetDepthWriteEnable\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetFrontFace,
        b"vkCmdSetFrontFace\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetPrimitiveTopology,
        b"vkCmdSetPrimitiveTopology\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetScissorWithCount,
        b"vkCmdSetScissorWithCount\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetStencilOp,
        b"vkCmdSetStencilOp\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetStencilTestEnable,
        b"vkCmdSetStencilTestEnable\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetViewportWithCount,
        b"vkCmdSetViewportWithCount\0",
        VkProcScope::Device,
    ),
];

const EXT_DYNAMIC_STATE_EXT_PROCS: [VkProcRequest; 12] = [
    VkProcRequest::new(
        VkProcSlot::CmdBindVertexBuffers2,
        b"vkCmdBindVertexBuffers2EXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetCullMode,
        b"vkCmdSetCullModeEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthBoundsTestEnable,
        b"vkCmdSetDepthBoundsTestEnableEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthCompareOp,
        b"vkCmdSetDepthCompareOpEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthTestEnable,
        b"vkCmdSetDepthTestEnableEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthWriteEnable,
        b"vkCmdSetDepthWriteEnableEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetFrontFace,
        b"vkCmdSetFrontFaceEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetPrimitiveTopology,
        b"vkCmdSetPrimitiveTopologyEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetScissorWithCount,
        b"vkCmdSetScissorWithCountEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetStencilOp,
        b"vkCmdSetStencilOpEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetStencilTestEnable,
        b"vkCmdSetStencilTestEnableEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetViewportWithCount,
        b"vkCmdSetViewportWithCountEXT\0",
        VkProcScope::Device,
    ),
];

const EXT_DYNAMIC_STATE2_CORE_PROCS: [VkProcRequest; 3] = [
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthBiasEnable,
        b"vkCmdSetDepthBiasEnable\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetPrimitiveRestartEnable,
        b"vkCmdSetPrimitiveRestartEnable\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetRasterizerDiscardEnable,
        b"vkCmdSetRasterizerDiscardEnable\0",
        VkProcScope::Device,
    ),
];

const EXT_DYNAMIC_STATE2_EXT_PROCS: [VkProcRequest; 3] = [
    VkProcRequest::new(
        VkProcSlot::CmdSetDepthBiasEnable,
        b"vkCmdSetDepthBiasEnableEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetPrimitiveRestartEnable,
        b"vkCmdSetPrimitiveRestartEnableEXT\0",
        VkProcScope::Device,
    ),
    VkProcRequest::new(
        VkProcSlot::CmdSetRasterizerDiscardEnable,
        b"vkCmdSetRasterizerDiscardEnableEXT\0",
        VkProcScope::Device,
    ),
];

/// Builds the complete, ordered list of Vulkan procs to acquire for
/// `VulkanInterface::VulkanInterface`.
pub fn build_proc_load_plan(
    _instance_version: u32,
    physical_device_version: u32,
    ext_flags: VkInterfaceExtFlags,
    is_android: bool,
) -> Vec<VkProcRequest> {
    let mut plan = Vec::with_capacity(VK_PROC_SLOT_COUNT);
    plan.extend_from_slice(&ALWAYS_REQUIRED_PROCS);

    // Functions for VK_KHR_create_renderpass2 or Vulkan 1.2
    if physical_device_version >= VK_API_VERSION_1_2 {
        plan.push(VkProcRequest::new(
            VkProcSlot::CreateRenderPass2,
            b"vkCreateRenderPass2\0",
            VkProcScope::Device,
        ));
    } else if ext_flags.has_create_renderpass2 {
        plan.push(VkProcRequest::new(
            VkProcSlot::CreateRenderPass2,
            b"vkCreateRenderPass2KHR\0",
            VkProcScope::Device,
        ));
    }

    // Functions for VK_EXT_extended_dynamic_state or Vulkan 1.3
    if physical_device_version >= VK_API_VERSION_1_3 {
        plan.extend_from_slice(&EXT_DYNAMIC_STATE_CORE_PROCS);
    } else if ext_flags.has_extended_dynamic_state {
        plan.extend_from_slice(&EXT_DYNAMIC_STATE_EXT_PROCS);
    }

    // Functions for VK_EXT_extended_dynamic_state2 or Vulkan 1.3
    if physical_device_version >= VK_API_VERSION_1_3 {
        plan.extend_from_slice(&EXT_DYNAMIC_STATE2_CORE_PROCS);
    } else if ext_flags.has_extended_dynamic_state2 {
        plan.extend_from_slice(&EXT_DYNAMIC_STATE2_EXT_PROCS);
    }

    // Functions for VK_EXT_vertex_input_dynamic_state
    if ext_flags.has_vertex_input_dynamic_state {
        plan.push(VkProcRequest::new(
            VkProcSlot::CmdSetVertexInput,
            b"vkCmdSetVertexInputEXT\0",
            VkProcScope::Device,
        ));
    }

    // Functions for VK_EXT_device_fault
    if ext_flags.has_device_fault {
        plan.push(VkProcRequest::new(
            VkProcSlot::GetDeviceFaultInfo,
            b"vkGetDeviceFaultInfoEXT\0",
            VkProcScope::Device,
        ));
    }

    // Functions for VK_EXT_host_image_copy or Vulkan 1.4
    if physical_device_version >= VK_API_VERSION_1_4 {
        plan.push(VkProcRequest::new(
            VkProcSlot::TransitionImageLayout,
            b"vkTransitionImageLayout\0",
            VkProcScope::Device,
        ));
        plan.push(VkProcRequest::new(
            VkProcSlot::CopyMemoryToImage,
            b"vkCopyMemoryToImage\0",
            VkProcScope::Device,
        ));
    } else if ext_flags.has_host_image_copy {
        plan.push(VkProcRequest::new(
            VkProcSlot::TransitionImageLayout,
            b"vkTransitionImageLayoutEXT\0",
            VkProcScope::Device,
        ));
        plan.push(VkProcRequest::new(
            VkProcSlot::CopyMemoryToImage,
            b"vkCopyMemoryToImageEXT\0",
            VkProcScope::Device,
        ));
    }

    // Android-only AHB procs
    if is_android && ext_flags.has_android_ahb_v2 {
        plan.push(VkProcRequest::new(
            VkProcSlot::GetAndroidHardwareBufferProperties,
            b"vkGetAndroidHardwareBufferPropertiesANDROID\0",
            VkProcScope::Device,
        ));
        plan.push(VkProcRequest::new(
            VkProcSlot::GetMemoryAndroidHardwareBuffer,
            b"vkGetMemoryAndroidHardwareBufferANDROID\0",
            VkProcScope::Device,
        ));
    }

    plan
}

/// Validates that every required proc for the given API version and extension flags
/// is non-null (present in `loaded_slots`), matching `VulkanInterface::validate`.
///
/// Returns `Ok(())` on success, or `Err(missing_slot)` for the first missing required proc.
pub fn validate_interface(
    _instance_version: u32,
    physical_device_version: u32,
    ext_flags: VkInterfaceExtFlags,
    is_android: bool,
    loaded_slots: &[bool],
) -> Result<(), VkProcSlot> {
    let is_loaded = |slot: VkProcSlot| -> bool {
        loaded_slots.get(slot as usize).copied().unwrap_or(false)
    };

    // All 152 core Vulkan 1.0 + 1.1 procs are always required.
    for req in &ALWAYS_REQUIRED_PROCS {
        if !is_loaded(req.slot) {
            return Err(req.slot);
        }
    }

    // VK_KHR_create_renderpass2 or Vulkan 1.2
    if physical_device_version >= VK_API_VERSION_1_2 || ext_flags.has_create_renderpass2 {
        if !is_loaded(VkProcSlot::CreateRenderPass2) {
            return Err(VkProcSlot::CreateRenderPass2);
        }
    }

    // VK_EXT_extended_dynamic_state or Vulkan 1.3
    if physical_device_version >= VK_API_VERSION_1_3 || ext_flags.has_extended_dynamic_state {
        for req in &EXT_DYNAMIC_STATE_CORE_PROCS {
            if !is_loaded(req.slot) {
                return Err(req.slot);
            }
        }
    }

    // VK_EXT_extended_dynamic_state2 or Vulkan 1.3
    if physical_device_version >= VK_API_VERSION_1_3 || ext_flags.has_extended_dynamic_state2 {
        for req in &EXT_DYNAMIC_STATE2_CORE_PROCS {
            if !is_loaded(req.slot) {
                return Err(req.slot);
            }
        }
    }

    // VK_EXT_vertex_input_dynamic_state
    if ext_flags.has_vertex_input_dynamic_state && !is_loaded(VkProcSlot::CmdSetVertexInput) {
        return Err(VkProcSlot::CmdSetVertexInput);
    }

    // VK_EXT_device_fault
    if ext_flags.has_device_fault && !is_loaded(VkProcSlot::GetDeviceFaultInfo) {
        return Err(VkProcSlot::GetDeviceFaultInfo);
    }

    // VK_EXT_host_image_copy or Vulkan 1.4
    if physical_device_version >= VK_API_VERSION_1_4 || ext_flags.has_host_image_copy {
        if !is_loaded(VkProcSlot::TransitionImageLayout) {
            return Err(VkProcSlot::TransitionImageLayout);
        }
        if !is_loaded(VkProcSlot::CopyMemoryToImage) {
            return Err(VkProcSlot::CopyMemoryToImage);
        }
    }

    // Android AHB
    if is_android && ext_flags.has_android_ahb_v2 {
        if !is_loaded(VkProcSlot::GetAndroidHardwareBufferProperties) {
            return Err(VkProcSlot::GetAndroidHardwareBufferProperties);
        }
        if !is_loaded(VkProcSlot::GetMemoryAndroidHardwareBuffer) {
            return Err(VkProcSlot::GetMemoryAndroidHardwareBuffer);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vk_types::VK_API_VERSION_1_1;

    #[test]
    fn vk11_plan_contains_only_core_152_when_no_extensions() {
        let plan = build_proc_load_plan(
            VK_API_VERSION_1_1,
            VK_API_VERSION_1_1,
            VkInterfaceExtFlags::default(),
            false,
        );
        assert_eq!(plan.len(), 152);
        // Verify unique slots
        let mut seen = [false; VK_PROC_SLOT_COUNT];
        for req in &plan {
            assert!(!seen[req.slot as usize], "duplicate slot {:?}", req.slot);
            seen[req.slot as usize] = true;
            assert!(req.name_cstr.ends_with(b"\0"));
        }
    }

    #[test]
    fn vk11_uses_extension_suffixes_while_vk14_uses_core_names() {
        let all_exts = VkInterfaceExtFlags {
            has_create_renderpass2: true,
            has_extended_dynamic_state: true,
            has_extended_dynamic_state2: true,
            has_vertex_input_dynamic_state: true,
            has_device_fault: true,
            has_host_image_copy: true,
            has_android_ahb_v2: true,
        };

        let plan_11 = build_proc_load_plan(VK_API_VERSION_1_1, VK_API_VERSION_1_1, all_exts, true);
        assert_eq!(plan_11.len(), VK_PROC_SLOT_COUNT);
        let find_name = |plan: &[VkProcRequest], slot: VkProcSlot| {
            plan.iter().find(|r| r.slot == slot).unwrap().name()
        };
        assert_eq!(find_name(&plan_11, VkProcSlot::CreateRenderPass2), "vkCreateRenderPass2KHR");
        assert_eq!(find_name(&plan_11, VkProcSlot::CmdSetCullMode), "vkCmdSetCullModeEXT");
        assert_eq!(
            find_name(&plan_11, VkProcSlot::CmdSetDepthBiasEnable),
            "vkCmdSetDepthBiasEnableEXT"
        );
        assert_eq!(
            find_name(&plan_11, VkProcSlot::CmdSetVertexInput),
            "vkCmdSetVertexInputEXT"
        );
        assert_eq!(
            find_name(&plan_11, VkProcSlot::GetDeviceFaultInfo),
            "vkGetDeviceFaultInfoEXT"
        );
        assert_eq!(
            find_name(&plan_11, VkProcSlot::TransitionImageLayout),
            "vkTransitionImageLayoutEXT"
        );
        assert_eq!(
            find_name(&plan_11, VkProcSlot::GetAndroidHardwareBufferProperties),
            "vkGetAndroidHardwareBufferPropertiesANDROID"
        );

        let plan_14 = build_proc_load_plan(VK_API_VERSION_1_4, VK_API_VERSION_1_4, all_exts, false);
        assert_eq!(plan_14.len(), VK_PROC_SLOT_COUNT - 2);
        assert_eq!(find_name(&plan_14, VkProcSlot::CreateRenderPass2), "vkCreateRenderPass2");
        assert_eq!(find_name(&plan_14, VkProcSlot::CmdSetCullMode), "vkCmdSetCullMode");
        assert_eq!(
            find_name(&plan_14, VkProcSlot::CmdSetDepthBiasEnable),
            "vkCmdSetDepthBiasEnable"
        );
        assert_eq!(
            find_name(&plan_14, VkProcSlot::TransitionImageLayout),
            "vkTransitionImageLayout"
        );
        assert_eq!(
            find_name(&plan_14, VkProcSlot::CopyMemoryToImage),
            "vkCopyMemoryToImage"
        );
    }

    #[test]
    fn validation_catches_missing_core_and_conditional_procs() {
        let mut loaded = [false; VK_PROC_SLOT_COUNT];
        for i in 0..152 {
            loaded[i] = true;
        }
        let no_exts = VkInterfaceExtFlags::default();
        assert_eq!(
            validate_interface(VK_API_VERSION_1_1, VK_API_VERSION_1_1, no_exts, false, &loaded),
            Ok(())
        );

        // Removing a core 1.1 proc fails
        loaded[VkProcSlot::CreateSamplerYcbcrConversion as usize] = false;
        assert_eq!(
            validate_interface(VK_API_VERSION_1_1, VK_API_VERSION_1_1, no_exts, false, &loaded),
            Err(VkProcSlot::CreateSamplerYcbcrConversion)
        );
        loaded[VkProcSlot::CreateSamplerYcbcrConversion as usize] = true;

        // Upgrading physical device to 1.2 requires CreateRenderPass2
        assert_eq!(
            validate_interface(VK_API_VERSION_1_2, VK_API_VERSION_1_2, no_exts, false, &loaded),
            Err(VkProcSlot::CreateRenderPass2)
        );
        loaded[VkProcSlot::CreateRenderPass2 as usize] = true;
        assert_eq!(
            validate_interface(VK_API_VERSION_1_2, VK_API_VERSION_1_2, no_exts, false, &loaded),
            Ok(())
        );

        // Enabling device fault extension requires GetDeviceFaultInfo
        let fault_ext = VkInterfaceExtFlags {
            has_device_fault: true,
            ..Default::default()
        };
        assert_eq!(
            validate_interface(VK_API_VERSION_1_2, VK_API_VERSION_1_2, fault_ext, false, &loaded),
            Err(VkProcSlot::GetDeviceFaultInfo)
        );
        loaded[VkProcSlot::GetDeviceFaultInfo as usize] = true;
        assert_eq!(
            validate_interface(VK_API_VERSION_1_2, VK_API_VERSION_1_2, fault_ext, false, &loaded),
            Ok(())
        );
    }

    #[test]
    fn ext_flags_from_vulkan_extensions_checks_min_versions() {
        let mut exts = VulkanExtensions::new();
        exts.merge_extension_names(
            [],
            [
                VK_KHR_CREATE_RENDERPASS_2_EXT_NAME,
                VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME,
            ],
        );
        exts.apply_spec_versions([
            (VK_KHR_CREATE_RENDERPASS_2_EXT_NAME, 1),
            (VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME, 1), // requires v2!
        ]);
        let flags = VkInterfaceExtFlags::from_extensions(&exts);
        assert!(flags.has_create_renderpass2);
        assert!(!flags.has_android_ahb_v2);

        exts.apply_spec_versions([(VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME, 2)]);
        let flags2 = VkInterfaceExtFlags::from_extensions(&exts);
        assert!(flags2.has_android_ahb_v2);
    }

    #[test]
    fn slot_to_functions_index_is_bijection() {
        let mut seen = [false; VK_PROC_SLOT_COUNT];
        for slot in 0..VK_PROC_SLOT_COUNT {
            let idx = slot_to_functions_index(slot);
            assert!(idx < VK_PROC_SLOT_COUNT, "slot {slot} -> out of range {idx}");
            assert!(!seen[idx], "duplicate functions index {idx} for slot {slot}");
            seen[idx] = true;
        }
        assert!(seen.iter().all(|&b| b));
        assert_eq!(VkProcSlot::CreateInstance.functions_field_index(), 0);
        assert_eq!(VkProcSlot::DestroyInstance.functions_field_index(), 1);
        assert_eq!(VkProcSlot::GetPhysicalDeviceProperties.functions_field_index(), 6);
        assert_eq!(VkProcSlot::QueueSubmit.functions_field_index(), 16);
        assert_eq!(VkProcSlot::CreateFence.functions_field_index(), 33);
        assert_eq!(VkProcSlot::CmdPipelineBarrier.functions_field_index(), 124);
        assert_eq!(VkProcSlot::CreateRenderPass2.functions_field_index(), 147);
        assert_eq!(VkProcSlot::CreateSamplerYcbcrConversion.functions_field_index(), 167);
        assert_eq!(VkProcSlot::GetDeviceFaultInfo.functions_field_index(), 169);
        assert_eq!(VkProcSlot::CopyMemoryToImage.functions_field_index(), 171);
    }
}
