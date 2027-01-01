//! Menjalankan `ui()` utuh tanpa jendela untuk tes interaksi.

use eframe::{egui, App as _};
use egui::Pos2;

use crate::app::DuCADApp;

pub(crate) const SCREEN: egui::Rect =
    egui::Rect { min: Pos2::ZERO, max: Pos2 { x: 1600.0, y: 900.0 } };

/// Menjalankan `ui()` UTUH tanpa GPU, jadi hit-test antar lapisan ikut teruji.
pub(crate) struct Rig {
    pub(crate) app: DuCADApp,
    pub(crate) ctx: egui::Context,
    pub(crate) frame: eframe::Frame,
    pub(crate) time: f64,
    pub(crate) screen: egui::Rect,
    /// Jarak waktu antar frame (detik).
    pub(crate) dt: f64,
    /// Safe area jendela tiruan.
    pub(crate) insets: egui::epaint::MarginF32,
    snapshot: Option<Snapshot>,
}

impl Rig {
    pub(crate) fn new(app: DuCADApp) -> Self {
        Self::with_screen(app, SCREEN)
    }

    pub(crate) fn with_screen(app: DuCADApp, screen: egui::Rect) -> Self {
        let mut r = Self {
            app,
            ctx: egui::Context::default(),
            frame: eframe::Frame::_new_kittest(),
            time: 0.0,
            screen,
            // Jeda besar: ketukan beruntun tidak terbaca sebagai klik ganda.
            dt: 0.2,
            insets: Default::default(),
            snapshot: std::env::var_os(SNAPSHOT_DIR_ENV).map(|_| Snapshot::default()),
        };
        // Font & gaya asli: lebar HUD harus sama dengan di aplikasi.
        ducad_ui::apply_theme(&r.ctx, ducad_ui::ThemeMode::Dark);
        r.settle();
        r
    }

    pub(crate) fn step(&mut self, events: Vec<egui::Event>) {
        self.time += self.dt;
        let mut input = egui::RawInput {
            screen_rect: Some(self.screen),
            time: Some(self.time),
            events,
            safe_area_insets: Some(egui::SafeAreaInsets(self.insets)),
            ..Default::default()
        };
        self.app.raw_input_hook(&self.ctx, &mut input);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        let textures = std::mem::take(&mut out.textures_delta);
        match &mut self.snapshot {
            Some(snap) => {
                snap.textures.append(textures);
                snap.shapes = std::mem::take(&mut out.shapes);
            }
            None => {
                let mut textures = textures;
                textures.clear();
            }
        }
    }

    pub(crate) fn settle(&mut self) {
        for _ in 0..3 {
            self.step(vec![]);
        }
    }

    pub(crate) fn click(&mut self, pos: Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.step(vec![egui::Event::PointerMoved(pos)]);
        self.step(vec![button(true)]);
        self.step(vec![button(false)]);
        self.step(vec![]);
    }

    pub(crate) fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        self.step(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        self.step(vec![]);
    }

    pub(crate) fn area(&self, id: &str) -> egui::Rect {
        self.ctx
            .memory(|m| m.area_rect(egui::Id::unique(id)))
            .unwrap_or_else(|| panic!("area {id} tidak tergambar"))
    }

    /// Klik kisi titik di atas sebuah area.
    pub(crate) fn click_all_over(&mut self, id: &str) {
        let r = self.area(id).shrink(6.0);
        let (nx, ny) = ((r.width() / 40.0).ceil().max(1.0), (r.height() / 35.0).ceil().max(1.0));
        for iy in 0..ny as usize {
            for ix in 0..nx as usize {
                let f = egui::vec2((ix as f32 + 0.5) / nx, (iy as f32 + 0.5) / ny);
                self.click(r.min + r.size() * f);
            }
        }
    }
}

/// Folder tujuan gambar [`Rig::snapshot`]; tanpa variabel ini tidak ada
/// gambar yang dibuat dan tes berjalan tanpa GPU.
const SNAPSHOT_DIR_ENV: &str = "DUCAD_SNAPSHOT_DIR";

#[derive(Default)]
struct Snapshot {
    textures: egui::TexturesDelta,
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        self.textures.clear();
    }
}

impl Rig {
    /// Simpan frame terakhir sebagai PNG untuk ditinjau mata. Scene 3D tidak
    /// ikut (butuh renderer aplikasi); hanya UI di atas latar polos.
    pub(crate) fn snapshot(&mut self, name: &str) {
        use eframe::egui_wgpu::{self, wgpu, RendererOptions, ScreenDescriptor};
        let Some(dir) = std::env::var_os(SNAPSHOT_DIR_ENV) else {
            return;
        };
        let Some(snap) = &self.snapshot else {
            return;
        };
        let scale = 2.0;
        let (w, h) = ((self.screen.width() * scale) as u32, (self.screen.height() * scale) as u32);
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = egui_wgpu::Renderer::new(&device, format, RendererOptions::default());
        for (id, deltas) in &snap.textures.set {
            for delta in deltas {
                renderer.update_texture(&device, &queue, *id, delta);
            }
        }
        let mut jobs = self.ctx.tessellate(snap.shapes.clone(), 1.0);
        jobs.retain(|j| matches!(j.primitive, egui::epaint::Primitive::Mesh(_)));
        let screen = ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: scale };
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut enc = device.create_command_encoder(&Default::default());
        renderer.update_buffers(&device, &queue, &mut enc, &jobs, &screen);
        {
            let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.07, g: 0.08, b: 0.1, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        let stride = (w * 4).next_multiple_of(256);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(stride * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([enc.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap();
        let pixels: Vec<u8> = data
            .chunks(stride as usize)
            .flat_map(|row| row[..(w * 4) as usize].iter().copied())
            .collect();
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        std::fs::create_dir_all(&dir).unwrap();
        image::save_buffer(path, &pixels, w, h, image::ColorType::Rgba8).unwrap();
    }
}
