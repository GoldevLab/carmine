//! Native visual check: cargo test --lib preview_deck -- --ignored --nocapture
use super::*;
use motor_gpu::{request_device, wgpu, Engine};
use table_scene::deck;

#[test]
#[ignore = "requires a graphics adapter"]
fn preview_deck() -> anyhow::Result<()> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let (_, device, queue) = pollster::block_on(request_device(&instance, None))?;
    let mut snap = Table::new().snapshot();
    snap.hero = [23, 12].map(Card::from_id);
    snap.board = [22, 8, 31, 50, 13].map(Card::from_id).to_vec();
    snap.street = rules::Street::River;
    snap.note = "RIVER".into();
    snap.bets[0] = 40;
    snap.bets[1] = 25;
    snap.pot = 120;
    snap.stacks[0] = 860;
    snap.stacks[1] = 835;
    snap.call_chips = 0;
    snap.min_to = 20;
    snap.half_to = 100;
    snap.half_ok = true;
    snap.pot_to = 200;
    let scene = build_scene(&snap);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut engine = pollster::block_on(Engine::new(&device, 1280, 720, format, &scene))?;
    engine.post = session::POST;
    let id = engine.add_character(&device, &queue, &deck::mesh()?)?;
    engine.set_character_palette(&queue, id, &deck::poses(&snap));
    let mut cast = pollster::block_on(crate::players::load_cast())?;
    let sit = cast.sit.as_ref();
    let mut ids = Vec::new();
    for seat in 0..cast.seats.len() {
        let id = engine.add_character(&device, &queue, cast.avatar(seat))?;
        let pose = cast.seats[seat]
            .palette(seat as f32 * 0.2, sit, players::Act::idle(), 1.0)
            .to_vec();
        engine.set_character_palette(&queue, id, &pose);
        engine.set_character_blink(&queue, id, 0.0);
        engine.set_character_mouth(&queue, id, 0.0);
        ids.push(id);
    }
    let hero = ids[0];
    let noir = ids[1];
    for (width, height, scale) in [(1280, 720, 1.), (768, 1664, 2.), (1024, 526, 1.)] {
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("deck preview"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        engine.resize(&device, width, height);
        let (w, h) = (width as f32, height as f32);
        let mut ui = UiList::new();
        draw_ui(
            &mut ui,
            &mut Vec::new(),
            &snap,
            "",
            w,
            h,
            scale,
            [-1.; 2],
            0.,
            &Bank::demo(),
            [0.0; 4],
            &std::array::from_fn(|_| None),
            [Vec3::ZERO; rules::MAX_SEATS],
            if height > width { 1.0 } else { 0.0 },
        );
        engine.set_ui(&device, &queue, &mut ui);
        let cam = if height > width { 1.0 } else { 0.0 };
        let frame = table_view(w, h, scale, 0., 0., cam);
        engine.render(
            &device,
            &queue,
            &frame,
            &target.create_view(&Default::default()),
        );

        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("deck readback"),
            size: u64::from(width * height * 4),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.expect("readback"));
        device.poll(wgpu::PollType::wait_indefinitely())?;
        let pixels = slice.get_mapped_range()?;
        let path = std::env::temp_dir().join(format!("carmine-deck-{width}.png"));
        let mut png = png::Encoder::new(std::fs::File::create(&path)?, width, height);
        png.set_color(png::ColorType::Rgba);
        png.write_header()?.write_image_data(&pixels)?;
        println!("{}", path.display());
    }
    engine.set_character_blink(&queue, hero, 1.0);
    engine.set_character_blink(&queue, noir, 1.0);
    let width = 1280;
    let height = 720;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("blink preview"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    engine.resize(&device, width, height);
    let frame = table_view(width as f32, height as f32, 1., 0., 0., 1.0);
    engine.render(
        &device,
        &queue,
        &frame,
        &target.create_view(&Default::default()),
    );
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("blink readback"),
        size: u64::from(width * height * 4),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
        },
        target.size(),
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.expect("readback"));
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let pixels = slice.get_mapped_range()?;
    let path = std::env::temp_dir().join("carmine-blink.png");
    let mut png = png::Encoder::new(std::fs::File::create(&path)?, width, height);
    png.set_color(png::ColorType::Rgba);
    png.write_header()?.write_image_data(&pixels)?;
    println!("{}", path.display());
    Ok(())
}
