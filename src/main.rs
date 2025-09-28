use std::process::{Command, Stdio};
use std::io::{Read, Write};
use std::thread;
// use async_channel::{Sender, Receiver};
use std::sync::mpsc::{channel, SyncSender, Receiver};
use std::sync::Mutex;
use image::{ImageBuffer, Rgba};

use bevy::prelude::*;
use bevy::tasks::futures_lite::future;
use bevy::tasks::{block_on, AsyncComputeTaskPool, Task};
use bevy::render::render_resource::{
    Extent3d,
    TextureDimension,
    TextureFormat, TextureUsages
};
use bevy::asset::RenderAssetUsages;

use std::time::{Instant, Duration};
use std::thread::sleep;

#[derive(Debug)]
enum MessageFromChannel {
    FrameData(Vec<u8>)
}

#[derive(Resource, Default)]
struct ImageFrame {
    handle: Handle<Image>,
    next_frame_time: f64,
    frame_period: f64,
    index: usize
}

#[derive(Resource)]
struct Channel {
    rx_updates: Mutex<Receiver<MessageFromChannel>> // receiver
}

fn handle_ffmpeg_process(tx_updates: SyncSender<MessageFromChannel>) {
    let output = Command::new("ffprobe")
        .args([
            "-v","error",
            "-select_streams","v:0",
            "-show_entries","stream=width,height,r_frame_rate",
            "-of","csv=p=0:s=x",
            "./assets/test.mp4"
        ])
        .output()
        .expect("ffprobe failed");

    let out = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = out.trim().split('x').collect();
    let w: u32 = parts[0].parse().unwrap();
    let h: u32 = parts[1].parse().unwrap();
    let fps_fraction = parts[2]; // e.g. "30000/1001"

    // convert fraction to f64 fps
    let fps: f64 = {
        let frac: Vec<&str> = fps_fraction.split('/').collect();
        let num: f64 = frac[0].parse().unwrap();
        let den: f64 = if frac.len() > 1 { frac[1].parse().unwrap() } else { 1.0 };
        num / den
    };

    println!("width {:?}", w);
    println!("height {:?}", h);
    println!("fps {:?}", fps);
    
    let width = 600;
    let height = 300;
    let frame_size = width * height * 4; // RGBA

    let mut child = Command::new("ffmpeg")
        .args(&[
            "-i", "./assets/test.mp4",
            "-vf", "scale=600:300",
            "-f", "rawvideo",
            "-pix_fmt", "rgba",
            "-"
        ])
        .stdout(Stdio::piped())
        .spawn()
        .expect("Failed to start ffmpeg");

    let stdout = child.stdout.as_mut().unwrap();

    // let mut i = 0;
    // loop {
    //     let mut buffer = vec![0u8; frame_size];
    //     match stdout.read_exact(&mut buffer) {
    //         Ok(_) => {
    //             // let frame: ImageBuffer<Rgba<u8>, _> =
    //             //     ImageBuffer::from_raw(width as u32, height as u32, buffer.clone())
    //             //     .expect("buffer size mismatch");

    //             // let name = format!("./frames/{}_frame.png", i);
    //             // frame.save(&name).expect("failed to save image");

    //             let _ = tx_updates.try_send(MessageFromChannel::FrameData(buffer));
    //         }
    //         Err(_) => break, // EOF
    //     }
    //     // i += 1;

    //     // if i == 5 {
    //     //     break
    //     // }
    // }
            
    let frame_period = Duration::from_secs_f64(1.0 / 100.0);
    let start_time = Instant::now();
    let mut frame_index = 0;

    loop {
        let mut buffer = vec![0u8; frame_size];
        match stdout.read_exact(&mut buffer) {
            Ok(_) => {
                let _ = tx_updates.try_send(MessageFromChannel::FrameData(buffer));

                // Calculate next frame time
                let next_frame_time = start_time + frame_period * frame_index;
                frame_index += 1;

                let now = Instant::now();
                if next_frame_time > now {
                    sleep(next_frame_time - now); // wait until next frame
                }
            }
            Err(_) => break, // EOF
        }
    }
}

fn setup_channel(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn(Camera2d::default());

    let (tx_updates, rx_updates) = std::sync::mpsc::sync_channel(1);

    // Spawn FFmpeg thread
    thread::spawn(move || {
        handle_ffmpeg_process(tx_updates);
    });

    commands.insert_resource(Channel {
        rx_updates: Mutex::new(rx_updates)
    });

    let width = 600;
    let height = 300;
    let frame_size = width * height * 4;

    let image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0u8; frame_size as usize],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD
    );
    // image.texture_descriptor.usage = TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING;
    let texture_handle = images.add(image);

    commands.insert_resource(
        ImageFrame {
            handle: texture_handle.clone(),
            next_frame_time: 0.0,
            frame_period: 1.0 / 30.0,
            index: 0
        }
    );
    commands.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ))
    .with_children(|p| {
        p.spawn(ImageNode::new(texture_handle));
    });

    // commands.spawn(Sprite::from_image(texture_handle));
}

fn handle_message_from_channel(
    time: Res<Time>,
    channel: Res<Channel>,
    mut image_frame: ResMut<ImageFrame>,
    mut images: ResMut<Assets<Image>>,
) {
    // let now = time.elapsed_secs_f64();

    // if now < image_frame.next_frame_time {
    //     return;
    // }

    let rx = channel.rx_updates.lock().unwrap();
    // Non-blocking read
    if let Ok(msg) = rx.try_recv() {
        // println!("receive {:?}", msg);
        match msg {
            MessageFromChannel::FrameData(data) => { 

                if let Some(image) = images.get_mut(&image_frame.handle) {
                    image.data = Some(data);

                    // let frame: ImageBuffer<Rgba<u8>, _> =
                    //     ImageBuffer::from_raw(720, 1280, data)
                    //     .expect("buffer size mismatch");

                    // let name = format!("./frames/{}_frame.png", image_frame.index);
                    // frame.save(&name).expect("failed to save image");
                    // image_frame.index += 1;
                }
                image_frame.next_frame_time += image_frame.frame_period;
            }
        }
    }
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Renderer".into(),
                position: WindowPosition::Centered(MonitorSelection::Index(1)),
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup_channel)
        .add_systems(Update, handle_message_from_channel)
        .run();
}
