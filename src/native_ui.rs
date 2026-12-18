//! Native egui composition shared by the editor and gameplay controls.
pub(crate) mod wind;

pub(crate) fn paint(
    renderer: &crate::render::Renderer,
    painter: &mut egui_wgpu::Renderer,
    context: &egui::Context,
    output: egui::FullOutput,
    target: &wgpu::TextureView,
    [width, height]: [u32; 2],
) {
    let ppp = output.pixels_per_point;
    let jobs = context.tessellate(output.shapes, ppp);
    for (id, delta) in &output.textures_delta.set {
        painter.update_texture(&renderer.device, &renderer.queue, *id, delta);
    }
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: ppp,
    };
    let mut encoder = renderer.device.create_command_encoder(&Default::default());
    let buffers = painter.update_buffers(
        &renderer.device,
        &renderer.queue,
        &mut encoder,
        &jobs,
        &screen,
    );
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("native UI composition"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        painter.render(&mut pass.forget_lifetime(), &jobs, &screen);
    }
    renderer
        .queue
        .submit(buffers.into_iter().chain([encoder.finish()]));
    for id in &output.textures_delta.free {
        painter.free_texture(id);
    }
}
