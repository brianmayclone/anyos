//! The scene through Vulkan with an ordinary swapchain.
use crate::scene::{Matrix, DRAWN, VERTEX_FLOATS};
use anyos_std::{println, vec, Vec};
use ash::{ext, khr, vk};
use core::ffi::c_void;

type Result<T> = core::result::Result<T, vk::Result>;
const DEPTH: vk::Format = vk::Format::D32_SFLOAT;
const PICTURES: usize = 2;

struct Picture {
    frame: vk::Framebuffer,
    view: vk::ImageView,
}

pub struct Vulkan {
    instance: ash::Instance,
    device: ash::Device,
    chains: khr::swapchain::Device,
    surfaces: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    chain: vk::SwapchainKHR,
    queue: vk::Queue,
    pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    /// One for each picture under way, mapped for ever.
    vertices: [(vk::Buffer, *mut f32); PICTURES],
    size: vk::Extent2D,
    pictures: Vec<Picture>,
    lists: Vec<vk::CommandBuffer>,
    taken: [vk::Semaphore; PICTURES],
    drawn: Vec<vk::Semaphore>,
    done: [vk::Fence; PICTURES],
    turn: usize,
}

fn words(code: &[u8]) -> Vec<u32> {
    code.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect()
}

impl Vulkan {
    pub fn new(vertices: &[f32]) -> Result<Self> {
        unsafe { Self::build(vertices) }
    }

    unsafe fn build(corners: &[f32]) -> Result<Self> {
        let get = libvulkan_client::open().ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
        let entry = ash::Entry::from_static_fn(ash::StaticFn {
            get_instance_proc_addr: core::mem::transmute::<libvulkan_client::GetInstanceProcAddr, vk::PFN_vkGetInstanceProcAddr>(get),
        });
        let about = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let names = [khr::surface::NAME.as_ptr(), ext::headless_surface::NAME.as_ptr()];
        let instance = entry.create_instance(
            &vk::InstanceCreateInfo::default().application_info(&about).enabled_extension_names(&names), None)?;
        let card = *instance.enumerate_physical_devices()?.first().ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
        println!("WINDOW vulkan uses {:?}", instance.get_physical_device_properties(card).device_name_as_c_str());

        let target = libvulkan_client::Window::new(&crate::VIEW);
        let mut info = vk::HeadlessSurfaceCreateInfoEXT::default();
        info.p_next = (&raw const target).cast::<c_void>();
        let surface = ext::headless_surface::Instance::new(&entry, &instance).create_headless_surface(&info, None)?;
        let surfaces = khr::surface::Instance::new(&entry, &instance);
        let family = 0;
        if !surfaces.get_physical_device_surface_support(card, family, surface)? {
            return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED);
        }
        let limits = surfaces.get_physical_device_surface_capabilities(card, surface)?;
        let format = surfaces.get_physical_device_surface_formats(card, surface)?[0];
        let size = limits.current_extent;

        let names = [khr::swapchain::NAME.as_ptr()];
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[1.0])];
        let device = instance.create_device(
            card, &vk::DeviceCreateInfo::default().queue_create_infos(&queues).enabled_extension_names(&names), None)?;
        let queue = device.get_device_queue(family, 0);
        let kinds = instance.get_physical_device_memory_properties(card);
        let memory = |need: vk::MemoryRequirements, wanted: vk::MemoryPropertyFlags| -> Result<vk::DeviceMemory> {
            let kind = (0..kinds.memory_type_count)
                .find(|&i| need.memory_type_bits >> i & 1 != 0 && kinds.memory_types[i as usize].property_flags.contains(wanted))
                .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(need.size).memory_type_index(kind), None)
        };

        let bytes = core::mem::size_of_val(corners);
        let mut vertices = [(vk::Buffer::null(), core::ptr::null_mut()); PICTURES];
        for (buffer, at) in &mut vertices {
            *buffer = device.create_buffer(
                &vk::BufferCreateInfo::default().size(bytes as u64).usage(vk::BufferUsageFlags::VERTEX_BUFFER), None)?;
            let place = memory(device.get_buffer_memory_requirements(*buffer),
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT)?;
            device.bind_buffer_memory(*buffer, place, 0)?;
            *at = device.map_memory(place, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?.cast::<f32>();
            core::ptr::copy_nonoverlapping(corners.as_ptr(), *at, corners.len());
        }

        let depth = device.create_image(&vk::ImageCreateInfo::default().image_type(vk::ImageType::TYPE_2D).format(DEPTH)
            .extent(size.into()).mip_levels(1).array_layers(1).samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT), None)?;
        let place = memory(device.get_image_memory_requirements(depth), vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        device.bind_image_memory(depth, place, 0)?;
        let view = |image, format, part| {
            device.create_image_view(&vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::TYPE_2D)
                .format(format).subresource_range(vk::ImageSubresourceRange::default().aspect_mask(part).level_count(1).layer_count(1)), None)
        };
        let depth = view(depth, DEPTH, vk::ImageAspectFlags::DEPTH)?;

        let parts = [
            vk::AttachmentDescription::default().format(format.format).samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR).store_op(vk::AttachmentStoreOp::STORE)
                .final_layout(vk::ImageLayout::PRESENT_SRC_KHR),
            vk::AttachmentDescription::default().format(DEPTH).samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR).store_op(vk::AttachmentStoreOp::DONT_CARE)
                .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL),
        ];
        let color = [vk::AttachmentReference { attachment: 0, layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL }];
        let behind = vk::AttachmentReference { attachment: 1, layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL };
        let steps = [vk::SubpassDescription::default().color_attachments(&color).depth_stencil_attachment(&behind)];
        // Both pictures share the depth, so one has to wait for the other.
        let stages = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
        let writes = vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE;
        let order = [vk::SubpassDependency::default().src_subpass(vk::SUBPASS_EXTERNAL).src_stage_mask(stages)
            .dst_stage_mask(stages).src_access_mask(writes).dst_access_mask(writes)];
        let pass = device.create_render_pass(
            &vk::RenderPassCreateInfo::default().attachments(&parts).subpasses(&steps).dependencies(&order), None)?;

        let turn = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::VERTEX, offset: 0, size: 64 }];
        let layout = device.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&turn), None)?;
        let shader = |code: &[u8]| device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words(code)), None);
        let (corner, dot) = (shader(include_bytes!(concat!(env!("SHADERS"), "/scene.vert.spv")))?,
            shader(include_bytes!(concat!(env!("SHADERS"), "/scene.frag.spv")))?);
        let stages = [
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(corner).name(c"main"),
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(dot).name(c"main"),
        ];
        let step = [vk::VertexInputBindingDescription { binding: 0, stride: 4 * VERTEX_FLOATS as u32, input_rate: vk::VertexInputRate::VERTEX }];
        let inputs = [0, 1].map(|i| vk::VertexInputAttributeDescription {
            location: i, binding: 0, format: vk::Format::R32G32B32_SFLOAT, offset: 12 * i });
        // Height below zero: up is up, as in OpenGL.
        let views = [vk::Viewport { x: 0.0, y: size.height as f32, width: size.width as f32, height: -(size.height as f32),
            min_depth: 0.0, max_depth: 1.0 }];
        let areas = [vk::Rect2D { offset: vk::Offset2D::default(), extent: size }];
        let mix = [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
        let pipeline = device.create_graphics_pipelines(vk::PipelineCache::null(), &[vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vk::PipelineVertexInputStateCreateInfo::default().vertex_binding_descriptions(&step).vertex_attribute_descriptions(&inputs))
            .input_assembly_state(&vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST))
            .viewport_state(&vk::PipelineViewportStateCreateInfo::default().viewports(&views).scissors(&areas))
            .rasterization_state(&vk::PipelineRasterizationStateCreateInfo::default().cull_mode(vk::CullModeFlags::BACK).line_width(1.0))
            .multisample_state(&vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1))
            .depth_stencil_state(&vk::PipelineDepthStencilStateCreateInfo::default().depth_test_enable(true).depth_write_enable(true).depth_compare_op(vk::CompareOp::LESS))
            .color_blend_state(&vk::PipelineColorBlendStateCreateInfo::default().attachments(&mix))
            .layout(layout).render_pass(pass)], None).map_err(|(_, why)| why)?[0];

        let chains = khr::swapchain::Device::new(&instance, &device);
        let chain = chains.create_swapchain(&vk::SwapchainCreateInfoKHR::default().surface(surface)
            .min_image_count(limits.min_image_count).image_format(format.format).image_color_space(format.color_space)
            .image_extent(size).image_array_layers(1).image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .pre_transform(limits.current_transform).composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(vk::PresentModeKHR::MAILBOX).clipped(true), None)?;
        let mut pictures = vec![];
        let mut drawn = vec![];
        for image in chains.get_swapchain_images(chain)? {
            let view = view(image, format.format, vk::ImageAspectFlags::COLOR)?;
            let frame = device.create_framebuffer(&vk::FramebufferCreateInfo::default().render_pass(pass)
                .attachments(&[view, depth]).width(size.width).height(size.height).layers(1), None)?;
            pictures.push(Picture { frame, view });
            drawn.push(device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?);
        }
        let pool = device.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER), None)?;
        let lists = device.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(PICTURES as u32))?;
        let mut taken = [vk::Semaphore::null(); PICTURES];
        let mut done = [vk::Fence::null(); PICTURES];
        for i in 0..PICTURES {
            taken[i] = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
            done[i] = device.create_fence(&vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED), None)?;
        }
        Ok(Self { chains, surfaces, surface, chain, queue, pass, layout, pipeline, vertices,
            size, pictures, lists, taken, drawn, done, turn: 0, instance, device })
    }

    /// `all` as for OpenGL, whose depth goes from -1 to 1. With `moved` the whole
    /// buffer gets new contents first.
    pub fn draw(&mut self, all: &Matrix, moved: Option<&[f32]>) -> Result<()> {
        let mut all = *all;
        for column in all.chunks_exact_mut(4) {
            column[2] = (column[2] + column[3]) * 0.5;
        }
        unsafe { self.commands(&all, moved) }
    }

    unsafe fn commands(&mut self, all: &Matrix, moved: Option<&[f32]>) -> Result<()> {
        let (d, turn) = (&self.device, self.turn);
        self.turn = (turn + 1) % PICTURES;
        d.wait_for_fences(&[self.done[turn]], true, u64::MAX)?;
        let (index, _) = self.chains.acquire_next_image(self.chain, u64::MAX, self.taken[turn], vk::Fence::null())?;
        d.reset_fences(&[self.done[turn]])?;
        // The fence says that nothing reads this one any more.
        let (buffer, at) = self.vertices[turn];
        if let Some(vertices) = moved {
            core::ptr::copy_nonoverlapping(vertices.as_ptr(), at, vertices.len());
        }
        let list = self.lists[turn];
        d.begin_command_buffer(list, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
        let empty = [vk::ClearValue { color: vk::ClearColorValue { float32: [0.1, 0.12, 0.15, 1.0] } },
            vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } }];
        d.cmd_begin_render_pass(list, &vk::RenderPassBeginInfo::default().render_pass(self.pass)
            .framebuffer(self.pictures[index as usize].frame).clear_values(&empty)
            .render_area(vk::Rect2D { offset: vk::Offset2D::default(), extent: self.size }), vk::SubpassContents::INLINE);
        d.cmd_bind_pipeline(list, vk::PipelineBindPoint::GRAPHICS, self.pipeline);
        d.cmd_bind_vertex_buffers(list, 0, &[buffer], &[0]);
        let bytes = core::slice::from_raw_parts(all.as_ptr().cast::<u8>(), 64);
        d.cmd_push_constants(list, self.layout, vk::ShaderStageFlags::VERTEX, 0, bytes);
        d.cmd_draw(list, DRAWN as u32, 1, 0, 0);
        d.cmd_end_render_pass(list);
        d.end_command_buffer(list)?;
        let (taken, drawn) = ([self.taken[turn]], [self.drawn[index as usize]]);
        d.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&[list]).wait_semaphores(&taken)
            .wait_dst_stage_mask(&[vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT]).signal_semaphores(&drawn)], self.done[turn])?;
        self.chains.queue_present(self.queue, &vk::PresentInfoKHR::default().wait_semaphores(&drawn)
            .swapchains(&[self.chain]).image_indices(&[index]))?;
        Ok(())
    }

    /// The device frees what belongs to it.
    pub fn close(self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            for picture in &self.pictures {
                self.device.destroy_framebuffer(picture.frame, None);
                self.device.destroy_image_view(picture.view, None);
            }
            self.chains.destroy_swapchain(self.chain, None);
            self.device.destroy_device(None);
            self.surfaces.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
        println!("WINDOW closed");
    }
}
