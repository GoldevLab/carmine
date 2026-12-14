use std::sync::Arc;

use anyhow::Result;
use glam::Vec3;
use motor_core::{FrameView, Scene};
use motor_gpu::{request_device, wgpu, Engine, PostSettings, Swapchain, UiList};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use crate::{players::Cast, rules::Snapshot, table_scene::deck};

// MSAA is already on. A short edge soften cleans the card silhouettes
// without washing the printed indices.
pub(super) const POST: PostSettings = PostSettings {
    exposure: 0.7,
    bloom: 0.012,
    #[cfg(feature = "extended-lighting")]
    grade: [0.98, 1.03, 0.96],
    #[cfg(feature = "extended-lighting")]
    grade_mix: 0.28,
    #[cfg(feature = "extended-lighting")]
    fxaa: 0.7,
};

pub struct Session {
    window: Arc<Window>,
    instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    swapchain: Swapchain,
    engine: Engine,
    deck_id: usize,
    seat_ids: Vec<usize>,
    cast: Cast,
    max_dim: u32,
    drawn: [u32; 2],
}

impl Session {
    pub async fn open(
        display: OwnedDisplayHandle,
        window: Arc<Window>,
        scene: &Scene,
    ) -> Result<Self> {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)),
        );
        let surface = instance.create_surface(window.clone())?;
        let (adapter, device, queue) = request_device(&instance, Some(&surface)).await?;
        let max_dim = adapter.limits().max_texture_dimension_2d.max(512);
        let size = window.inner_size();
        let w = size.width.clamp(1, max_dim);
        let h = size.height.clamp(1, max_dim);
        let swapchain = Swapchain::new(surface, &adapter, &device, w, h)?;
        let mut engine = Engine::new(&device, w, h, swapchain.view_format(), scene).await?;
        engine.post = POST;
        let deck_id = engine.add_character(&device, &queue, &deck::mesh()?)?;
        #[cfg(target_arch = "wasm32")]
        crate::report_web_progress(0.45, "Sentando a los jugadores…");
        let cast = crate::players::load_cast().await?;
        let mut seat_ids = Vec::with_capacity(cast.seats.len());
        for seat in 0..cast.seats.len() {
            seat_ids.push(engine.add_character(&device, &queue, cast.avatar(seat))?);
        }
        Ok(Self {
            window,
            instance,
            device,
            queue,
            swapchain,
            engine,
            deck_id,
            seat_ids,
            cast,
            max_dim,
            drawn: [w, h],
        })
    }

    pub fn window(&self) -> &Arc<Window> {
        &self.window
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        let w = width.clamp(1, self.max_dim);
        let h = height.clamp(1, self.max_dim);
        if self.drawn == [w, h] {
            return;
        }
        self.drawn = [w, h];
        self.swapchain.resize(&self.device, w, h);
        self.engine.resize(&self.device, w, h);
    }

    pub fn set_stage(&mut self, scene: &Scene, snap: &Snapshot) {
        self.engine
            .set_stage(&self.device, &self.queue, scene);
        self.engine
            .set_character_palette(&self.queue, self.deck_id, &deck::poses(snap));
    }

    pub fn salt(&self, seat: usize) -> u8 {
        self.cast
            .files
            .get(seat)
            .map(|file| crate::players::file_salt(file))
            .unwrap_or(seat as u8)
    }

    pub fn pose_players(
        &mut self,
        time: f32,
        acts: &[crate::players::Act; crate::rules::MAX_SEATS],
        gain: f32,
        mouth: [f32; crate::rules::MAX_SEATS],
    ) {
        let sit = self.cast.sit.as_ref();
        for seat in 0..self.cast.seats.len() {
            let pose = self.cast.seats[seat]
                .palette(time + seat as f32 * 0.37, sit, acts[seat], gain)
                .to_vec();
            let id = self.seat_ids[seat];
            self.engine.set_character_palette(&self.queue, id, &pose);
            self.engine.set_character_blink(
                &self.queue,
                id,
                crate::players::blink_weight(time, seat as f32 * 0.41),
            );
            self.engine.set_character_mouth(&self.queue, id, mouth[seat]);
        }
    }

    pub fn heads(&self) -> [Vec3; crate::rules::MAX_SEATS] {
        let mut heads = [Vec3::ZERO; crate::rules::MAX_SEATS];
        for (seat, player) in self.cast.seats.iter().enumerate() {
            heads[seat] = player.head();
        }
        heads
    }

    pub fn set_ui(&mut self, list: &mut UiList) {
        self.engine.set_ui(&self.device, &self.queue, list);
    }

    pub fn render(&mut self, frame: &FrameView) -> Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let (texture, reconfigure) = match self.swapchain.acquire() {
            wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.swapchain.reconfigure(&self.device);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                let surface = self.instance.create_surface(self.window.clone())?;
                self.swapchain.replace(surface, &self.device);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => return Ok(()),
        };
        let target = self.swapchain.view(&texture);
        self.engine
            .render(&self.device, &self.queue, frame, &target);
        self.window.pre_present_notify();
        self.queue.present(texture);
        if reconfigure {
            self.swapchain.reconfigure(&self.device);
        }
        Ok(())
    }
}
