mod args;

use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use icam_core::{
    AudioSink, NullAudioSink, NullVideoSink, SessionConfig, StreamSession, VideoSink, discover_all,
};
use icam_linux::{
    PipeWireMicConfig, PipeWireMicSink, V4l2Config, V4l2FfmpegSink, find_video_devices,
    format_report, probe_environment, select_default_video_device,
};

use crate::args::{Command, ConnectArgs, ConnectMode, parse_args, usage_text};

fn main() -> ExitCode {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let command = match parse_args(&raw_args) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("Lỗi: {err}");
            eprintln!("\n{}", usage_text());
            return ExitCode::FAILURE;
        }
    };

    match command {
        Command::Help => {
            print!("{}", usage_text());
            ExitCode::SUCCESS
        }
        Command::Version => {
            println!("icam-server {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Command::Doctor => {
            let report = probe_environment();
            print!("{}", format_report(&report));
            ExitCode::SUCCESS
        }
        Command::Discover => run_discover(),
        Command::Connect(connect) => run_connect(connect),
    }
}

fn run_discover() -> ExitCode {
    let devices = discover_all();
    if devices.is_empty() {
        println!("Không tìm thấy iPhone nào trên USB (usbmuxd) hoặc Wi-Fi (_icam._tcp).");
        return ExitCode::SUCCESS;
    }

    println!("Tìm thấy {} thiết bị:", devices.len());
    for dev in devices {
        println!(
            "  - [{}] {} -> {}:{}",
            dev.transport.label(),
            dev.name,
            dev.address,
            dev.port
        );
    }
    ExitCode::SUCCESS
}

fn run_connect(args: ConnectArgs) -> ExitCode {
    let video_sink: Box<dyn VideoSink> = if args.no_video {
        println!("Video: đã tắt (--no-video)");
        Box::new(NullVideoSink)
    } else {
        let device = args
            .video_dev
            .or_else(|| select_default_video_device(&find_video_devices()));
        let Some(dev_path) = device else {
            eprintln!(
                "Lỗi: không tìm thấy thiết bị /dev/video*. Chạy 'icam-server doctor' để kiểm tra hoặc truyền --video-dev /dev/video2."
            );
            return ExitCode::FAILURE;
        };
        match V4l2FfmpegSink::spawn(&V4l2Config::new(&dev_path)) {
            Ok(sink) => {
                println!("Video: xuất tới {} (FFmpeg H.264 -> V4L2)", sink.device());
                Box::new(sink)
            }
            Err(err) => {
                eprintln!("Lỗi khởi tạo video sink: {err}");
                return ExitCode::FAILURE;
            }
        }
    };

    let audio_sink: Box<dyn AudioSink> = if args.no_audio {
        println!("Audio: đã tắt (--no-audio)");
        Box::new(NullAudioSink)
    } else {
        match PipeWireMicSink::spawn(&PipeWireMicConfig::default()) {
            Ok(sink) => {
                println!(
                    "Audio: micro ảo '{}' (48kHz mono S16LE)",
                    sink.source_name()
                );
                Box::new(sink)
            }
            Err(err) => {
                eprintln!("Cảnh báo: không tạo được micro ảo ({err}), tiếp tục không âm thanh.");
                Box::new(NullAudioSink)
            }
        }
    };

    let config = match args.mode {
        ConnectMode::Wifi { addr } => {
            println!("Kết nối Wi-Fi tới {addr} (nhấn Ctrl+C để dừng)...");
            SessionConfig::wifi(addr)
        }
        ConnectMode::Usb {
            serial,
            port,
            iproxy,
        } => {
            println!(
                "Kết nối USB (cổng {port}, fallback iproxy={iproxy}) (nhấn Ctrl+C để dừng)..."
            );
            SessionConfig::usb(serial, port, iproxy)
        }
    };

    let (controller, handle) = StreamSession::start(config, video_sink, audio_sink);
    let mut last_log = String::new();

    while !handle.is_finished() {
        let snap = controller.snapshot();
        let line = format!(
            "[{}] {} | {:.1} fps | {:.0} kbps | video={} audio={} drop={} | mic={:.0}%",
            snap.state.label(),
            if snap.endpoint.is_empty() {
                "-"
            } else {
                &snap.endpoint
            },
            snap.stats.fps,
            snap.stats.bitrate_kbps,
            snap.stats.video_packets,
            snap.stats.audio_packets,
            snap.stats.dropped_packets,
            snap.stats.audio_level.peak * 100.0
        );
        if line != last_log {
            println!("{line}");
            last_log = line;
        }
        if let Some(err) = snap.last_error {
            eprintln!("Trạng thái lỗi: {err}");
        }
        thread::sleep(Duration::from_secs(1));
    }

    let _ = handle.join();
    ExitCode::SUCCESS
}
