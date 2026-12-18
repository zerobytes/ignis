//! One more native surface, sharing the game's event loop, device and service.
//! Only input and low-frequency telemetry redraw this surface.
use super::{
    ActiveEventLoop, Arc, Duration, Instant, KeyCode, Mutex, PhysicalKey, Renderer, Service,
    WindowEvent, WindowId,
};
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    window::Window as Native,
};
mod ui;

pub(super) struct Window {
    native: Arc<Native>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: egui_wgpu::Renderer,
    input: egui_winit::State,
    context: egui::Context,
    panel: ui::Panel,
    occluded: bool,
    refresh: Instant,
}

impl Window {
    pub(super) fn open(
        events: &ActiveEventLoop,
        instance: &wgpu::Instance,
        renderer: &Renderer,
        game: &Native,
    ) -> anyhow::Result<Self> {
        let native = Arc::new(
            events.create_window(
                Native::default_attributes()
                    .with_title("Ignis · Controles ao vivo")
                    .with_inner_size(LogicalSize::new(414., 760.))
                    .with_min_inner_size(LogicalSize::new(365., 440.))
                    .with_visible(false)
                    .with_active(false),
            )?,
        );
        let surface = instance.create_surface(native.clone())?;
        let size = native.inner_size();
        let mut config = surface
            .get_default_config(&renderer.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| anyhow::anyhow!("Unsupported controls surface"))?;
        config.format = renderer.format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&renderer.device, &config);
        let context = egui::Context::default();
        ui::configure(&context);
        let input = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            native.as_ref(),
            Some(native.scale_factor() as f32),
            native.theme(),
            None,
        );
        let painter = egui_wgpu::Renderer::new(
            &renderer.device,
            renderer.format,
            egui_wgpu::RendererOptions::PREDICTABLE,
        );
        // Keep the authored game viewport intact even on small displays.
        if let Some(screen) = game.current_monitor()
            && let Ok(pos) = game.outer_position()
        {
            let gap = (12. * game.scale_factor()) as i32;
            let width = screen.size().width as i32;
            let left = screen.position().x;
            let right = left + width - native.outer_size().width as i32;
            let offset = game.outer_size().width as i32 + gap;
            let x = if right - left >= offset {
                // Leave room on both edges for desktop docks. macOS will
                // otherwise slide a flush-right panel over the game window.
                let x = left + (right - left - offset) / 2;
                if x != pos.x {
                    game.set_outer_position(PhysicalPosition::new(x, pos.y));
                }
                x + offset
            } else {
                right.max(left)
            };
            native.set_outer_position(PhysicalPosition::new(x, pos.y));
        }
        native.set_visible(true);
        native.request_redraw();
        Ok(Self {
            native,
            surface,
            config,
            painter,
            input,
            context,
            panel: Default::default(),
            occluded: false,
            refresh: Instant::now(),
        })
    }

    pub(super) fn id(&self) -> WindowId {
        self.native.id()
    }

    pub(super) fn refresh_if_due(&self) {
        if !self.occluded && Instant::now() >= self.refresh {
            self.native.request_redraw();
        }
    }

    pub(super) fn handle(
        &mut self,
        event: &WindowEvent,
        renderer: &Renderer,
        service: &Mutex<Service>,
    ) -> bool {
        let response = self.input.on_window_event(&self.native, event);
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => return false,
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed()
                    && !event.repeat
                    && event.physical_key == PhysicalKey::Code(KeyCode::F6) =>
            {
                return false;
            }
            WindowEvent::Occluded(v) => self.occluded = *v,
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                self.config.width = size.width;
                self.config.height = size.height;
                self.surface.configure(&renderer.device, &self.config);
                self.native.request_redraw();
            }
            WindowEvent::RedrawRequested if !self.occluded => {
                if let Err(error) = self.draw(renderer, service) {
                    eprintln!("Gameplay controls: {error}");
                    return false;
                }
            }
            _ => {}
        }
        // egui-winit also marks RedrawRequested itself as repainting.
        // Forward only input invalidation to avoid a permanent redraw loop.
        if response.repaint && !self.occluded && !matches!(event, WindowEvent::RedrawRequested) {
            self.native.request_redraw();
        }
        true
    }

    fn draw(&mut self, renderer: &Renderer, service: &Mutex<Service>) -> anyhow::Result<()> {
        self.refresh = Instant::now() + Duration::from_millis(250);
        let size = self.native.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&renderer.device, &self.config);
                return Ok(());
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        self.context
            .begin_pass(self.input.take_egui_input(&self.native));
        self.panel.show(&self.context, &mut service.lock().unwrap());
        let mut output = self.context.end_pass();
        self.input
            .handle_platform_output(&self.native, std::mem::take(&mut output.platform_output));
        if let Some(view) = output.viewport_output.get(&egui::ViewportId::ROOT) {
            self.refresh = self
                .refresh
                .min(Instant::now() + view.repaint_delay.min(Duration::from_millis(250)));
        }
        let target = frame.texture.create_view(&Default::default());
        crate::native_ui::paint(
            renderer,
            &mut self.painter,
            &self.context,
            output,
            &target,
            [self.config.width, self.config.height],
        );
        frame.present();
        Ok(())
    }
}
