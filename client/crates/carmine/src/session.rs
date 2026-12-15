use std::sync::Arc;

use anyhow::Result;
use glam::Vec3;
use motor_core::{FrameView, Scene};
use motor_gpu::{PostSettings, UiList};
use motor_runtime::GpuSession;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use crate::{players::Cast, rules::Snapshot, table_scene::deck};

// MSAA is already on. A short edge soften cleans the card silhouettes
// without washing the printed indices.
pub(super) const POST: PostSettings = PostSettings {
    exposure: 0.7,
    bloom: 0.012,
    grade: [0.98, 1.03, 0.96],
    grade_mix: 0.28,
    fxaa: 0.7,
};

pub struct Session {
    gpu: GpuSession,
    deck_id: usize,
    seat_ids: Vec<usize>,
    cast: Cast,
}

impl Session {
    pub async fn open(
        display: OwnedDisplayHandle,
        window: Arc<Window>,
        scene: &Scene,
    ) -> Result<Self> {
        let mut gpu = GpuSession::open(display, window, scene).await?;
        *gpu.post_mut() = POST;
        let deck_id = gpu
            .engine
            .add_character(&gpu.device, &gpu.queue, &deck::mesh()?)?;
        #[cfg(target_arch = "wasm32")]
        crate::report_web_progress(0.45, "Sentando a los jugadores…");
        let cast = crate::players::load_cast().await?;
        let mut seat_ids = Vec::with_capacity(cast.seats.len());
        for seat in 0..cast.seats.len() {
            seat_ids.push(
                gpu.engine
                    .add_character(&gpu.device, &gpu.queue, cast.avatar(seat))?,
            );
        }
        Ok(Self {
            gpu,
            deck_id,
            seat_ids,
            cast,
        })
    }

    pub fn window(&self) -> &Arc<Window> {
        self.gpu.window()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
    }

    pub fn set_stage(&mut self, scene: &Scene, snap: &Snapshot) {
        self.gpu
            .engine
            .set_stage(&self.gpu.device, &self.gpu.queue, scene);
        self.gpu.engine.set_character_palette(
            &self.gpu.queue,
            self.deck_id,
            &deck::poses(snap),
        );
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
            self.gpu
                .engine
                .set_character_palette(&self.gpu.queue, id, &pose);
            self.gpu.engine.set_character_blink(
                &self.gpu.queue,
                id,
                crate::players::blink_weight(time, seat as f32 * 0.41),
            );
            self.gpu
                .engine
                .set_character_mouth(&self.gpu.queue, id, mouth[seat]);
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
        self.gpu
            .engine
            .set_ui(&self.gpu.device, &self.gpu.queue, list);
    }

    pub fn render(&mut self, frame: &FrameView) -> Result<()> {
        self.gpu.render(frame)
    }
}
