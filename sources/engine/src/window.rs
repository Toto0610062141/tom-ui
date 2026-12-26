//! Mode fenetre (feature `window`) : boucle winit pompee a chaque frame
//! (`pump_app_events`) + presentation wgpu du buffer logiciel en texture
//! plein ecran. NON TESTE en reel dans la VM de build (aucun affichage) :
//! ce chemin compile, le mode headless est le chemin teste.
//!
//! Evenements produits : clics souris convertis par hit-test sur le
//! dernier layout ; saisie clavier pour le champ focalise (tampon par
//! champ, Entree ou frappe -> evenement selon le contrat).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::{Window, WindowAttributes, WindowId};

use crate::{hit_test, Buffer, Engine, Node};

pub struct WinState {
    event_loop: EventLoop<()>,
    app: App,
}

struct App {
    attrs: WindowAttributes,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    device: Option<wgpu::Device>,
    queue: Option<wgpu::Queue>,
    config: Option<wgpu::SurfaceConfiguration>,
    pipeline: Option<wgpu::RenderPipeline>,
    bind_layout: Option<wgpu::BindGroupLayout>,
    texture: Option<wgpu::Texture>,
    tex_size: (u32, u32),
    bind_group: Option<wgpu::BindGroup>,
    cursor: (f64, f64),
    focused: Option<String>,
    inputs: HashMap<String, String>,
    pending: VecDeque<String>,
    root: Option<Node>,
}

impl App {
    fn new(attrs: WindowAttributes) -> Self {
        App {
            attrs,
            window: None,
            surface: None,
            device: None,
            queue: None,
            config: None,
            pipeline: None,
            bind_layout: None,
            texture: None,
            tex_size: (0, 0),
            bind_group: None,
            cursor: (0.0, 0.0),
            focused: None,
            inputs: HashMap::new(),
            pending: VecDeque::new(),
            root: None,
        }
    }

    fn init_gpu(&mut self, window: Arc<Window>) {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(_) => return,
        };
        let adapter = match pollster::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::default(),
                compatible_surface: Some(&surface),
                force_fallback_adapter: true,
            },
        )) {
            Some(a) => a,
            None => return,
        };
        let (device, queue) = match pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("tomui"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                memory_hints: Default::default(),
            },
            None,
        )) {
            Ok(v) => v,
            Err(_) => return,
        };
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or_else(|| {
                caps.formats
                    .first()
                    .copied()
                    .unwrap_or(wgpu::TextureFormat::Rgba8Unorm)
            });
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tomui-blit"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tomui-blit-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tomui-blit-pl"),
            bind_group_layouts: &[&bind_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tomui-blit-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        self.surface = Some(surface);
        self.device = Some(device);
        self.queue = Some(queue);
        self.config = Some(config);
        self.pipeline = Some(pipeline);
        self.bind_layout = Some(bind_layout);
        self.window = Some(window);
    }

    fn present(&mut self, buf: &Buffer) {
        let (surface, device, queue) = match (&self.surface, &self.device, &self.queue) {
            (Some(s), Some(d), Some(q)) => (s, d, q),
            _ => return,
        };
        let (bw, bh) = (buf.w as u32, buf.h as u32);
        if self.texture.is_none() || self.tex_size != (bw, bh) {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("tomui-frame"),
                size: wgpu::Extent3d {
                    width: bw,
                    height: bh,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Nearest,
                min_filter: wgpu::FilterMode::Nearest,
                ..Default::default()
            });
            self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tomui-blit-bg"),
                layout: self.bind_layout.as_ref().unwrap(),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            }));
            self.texture = Some(tex);
            self.tex_size = (bw, bh);
        }
        let tex = self.texture.as_ref().unwrap();
        // Durcissement C1 (fiche du 23 déc. 2026) : wgpu exige un
        // bytes_per_row multiple de 256. Si la ligne brute (4 * bw) ne
        // l'est pas, on copie l'image dans un tampon intermédiaire
        // paddé ligne par ligne.
        let raw_row = 4 * bw;
        let row = raw_row.next_multiple_of(256);
        let padded;
        let data: &[u8] = if row == raw_row {
            &buf.data
        } else {
            let mut v = vec![0u8; (row * bh) as usize];
            for y in 0..bh as usize {
                let src = y * raw_row as usize;
                let dst = y * row as usize;
                let n = raw_row as usize;
                v[dst..dst + n].copy_from_slice(&buf.data[src..src + n]);
            }
            padded = v;
            &padded
        };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(bh),
            },
            wgpu::Extent3d {
                width: bw,
                height: bh,
                depth_or_array_layers: 1,
            },
        );
        let frame = match surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("tomui-encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tomui-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(self.pipeline.as_ref().unwrap());
            pass.set_bind_group(0, self.bind_group.as_ref().unwrap(), &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(std::iter::once(encoder.finish()));
        frame.present();
    }

    fn on_click(&mut self) {
        let root = match &self.root {
            Some(r) => r.clone(),
            None => return,
        };
        let win = match &self.window {
            Some(w) => w,
            None => return,
        };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let px = (self.cursor.0 / size.width as f64 * root.rect.2 as f64) as i32;
        let py = (self.cursor.1 / size.height as f64 * root.rect.3 as f64) as i32;
        let node = match hit_test(&root, px, py) {
            Some(n) => n.clone(),
            None => {
                self.focused = None;
                return;
            }
        };
        let id = node.id().to_string();
        match node.kind.as_str() {
            "button" => self.pending.push_back(format!("click:{}", id)),
            "checkbox" | "switch" => self.pending.push_back(format!("toggle:{}", id)),
            "navbar" => self.pending.push_back(format!("nav:{}", id)),
            "slider" => {
                let min = node.i("min", 0);
                let max = node.i("max", 100);
                let frac = if node.rect.2 > 0 {
                    (px - node.rect.0) as f32 / node.rect.2 as f32
                } else {
                    0.0
                };
                let v = min + (frac.clamp(0.0, 1.0) * (max - min) as f32).round() as i32;
                self.pending.push_back(format!("slide:{}:{}", id, v));
            }
            "tabbar" => {
                let tabs: Vec<&str> = node.s("tabs").split('|').collect();
                if !tabs.is_empty() {
                    let idx = ((px - node.rect.0) * tabs.len() as i32 / node.rect.2.max(1))
                        .clamp(0, tabs.len() as i32 - 1);
                    self.pending.push_back(format!("tab:{}:{}", id, idx));
                }
            }
            "dropdown" => {
                let opts: Vec<&str> = node.s("options").split('|').collect();
                if !opts.is_empty() && opts[0] != "" {
                    let cur = opts.iter().position(|o| *o == node.s("value")).unwrap_or(0);
                    let next = opts[(cur + 1) % opts.len()];
                    self.pending
                        .push_back(format!("select:{}:{}", id, next));
                }
            }
            "textfield" | "textarea" => {
                self.focused = Some(id.clone());
                self.inputs.entry(id).or_insert_with(|| node.s("value").to_string());
            }
            _ => {}
        }
    }
}

const SHADER: &str = r#"
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    var o: VsOut;
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var u = array<vec2<f32>, 3>(vec2<f32>(0.0, 1.0), vec2<f32>(2.0, 1.0), vec2<f32>(0.0, -1.0));
    o.pos = vec4<f32>(p[i], 0.0, 1.0);
    o.uv = u[i];
    return o;
}
@fragment fn fs(o: VsOut) -> @location(0) vec4<f32> {
    return textureSample(tex, samp, o.uv);
}
"#;

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            if let Ok(win) = event_loop.create_window(self.attrs.clone()) {
                self.init_gpu(Arc::new(win));
            }
        }
    }

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.pending.push_back("quit".to_string());
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.on_click();
            }
            WindowEvent::Resized(size) => {
                if let (Some(surface), Some(device), Some(config)) =
                    (&self.surface, &self.device, &mut self.config)
                {
                    config.width = size.width.max(1);
                    config.height = size.height.max(1);
                    surface.configure(device, config);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        state: ElementState::Pressed,
                        logical_key,
                        text,
                        ..
                    },
                ..
            } => {
                if let Some(fid) = self.focused.clone() {
                    let entry = self.inputs.entry(fid.clone()).or_default();
                    match logical_key {
                        Key::Named(NamedKey::Enter) => {
                            let v = entry.clone();
                            self.pending.push_back(format!("input:{}:{}", fid, v));
                        }
                        Key::Named(NamedKey::Backspace) => {
                            entry.pop();
                        }
                        _ => {
                            if let Some(t) = text {
                                for ch in t.chars() {
                                    if !ch.is_control() {
                                        entry.push(ch);
                                    }
                                }
                                let v = entry.clone();
                                self.pending.push_back(format!("input:{}:{}", fid, v));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

thread_local! {
    static WIN: RefCell<Option<WinState>> = const { RefCell::new(None) };
    static WIN_FAILED: RefCell<bool> = const { RefCell::new(false) };
}

/// Rend la frame courante dans la fenetre et retourne au plus un
/// evenement reel. En cas d'echec d'initialisation (pas d'affichage,
/// pas de GPU), retourne "quit" et desactive le mode fenetre.
pub fn pump(engine: &mut Engine) -> String {
    if WIN_FAILED.with(|f| *f.borrow()) {
        return "quit".to_string();
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pump_inner(engine)));
    match result {
        Ok(ev) => ev,
        Err(_) => {
            WIN_FAILED.with(|f| *f.borrow_mut() = true);
            "quit".to_string()
        }
    }
}

fn pump_inner(engine: &mut Engine) -> String {
    let root = match &engine.root {
        Some(r) => r.clone(),
        None => return "quit".to_string(),
    };
    WIN.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let event_loop = match EventLoop::new() {
                Ok(el) => el,
                Err(_) => {
                    WIN_FAILED.with(|f| *f.borrow_mut() = true);
                    return "quit".to_string();
                }
            };
            let title = root.s_or("title", "TOM UI").to_string();
            let attrs = WindowAttributes::default()
                .with_title(title)
                .with_inner_size(winit::dpi::LogicalSize::new(
                    root.rect.2.max(1) as f64,
                    root.rect.3.max(1) as f64,
                ));
            *slot = Some(WinState {
                event_loop,
                app: App::new(attrs),
            });
        }
        let win = slot.as_mut().unwrap();
        win.app.root = Some(root);
        win.event_loop
            .pump_app_events(Some(Duration::from_millis(10)), &mut win.app);
        if let Some(buf) = &engine.buffer {
            win.app.present(buf);
        }
        win.app.pending.pop_front().unwrap_or_default()
    })
}
