use std::io::{self, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use icam_core::{AudioSink, SessionConfig, SessionState, StreamSession, VideoSink};
use icam_protocol::{
    AudioMode, CameraLens, Codec, ControlMessage, DEFAULT_AUDIO_SAMPLE_RATE, FLAG_CONFIG,
    FLAG_KEYFRAME, HelloPayload, PROTOCOL_VERSION, PacketFrame, PacketHeader, StatusPayload,
    StreamKind, StreamOrientation, VideoPreset, encode_control_frame, read_frame, write_frame,
};

struct MockVideoSink {
    packets: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl VideoSink for MockVideoSink {
    fn write_packet(&mut self, _header: &PacketHeader, payload: &[u8]) -> Result<(), String> {
        self.packets
            .lock()
            .map_err(|_| "không thể khóa buffer video giả".to_string())?
            .push(payload.to_vec());
        Ok(())
    }
}

struct MockAudioSink {
    packets: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl AudioSink for MockAudioSink {
    fn write_pcm(&mut self, _header: &PacketHeader, payload: &[u8]) -> Result<(), String> {
        self.packets
            .lock()
            .map_err(|_| "không thể khóa buffer audio giả".to_string())?
            .push(payload.to_vec());
        Ok(())
    }
}

fn build_pcm_chunk(amplitude: i16, samples: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples * 2);
    for idx in 0..samples {
        let value = if idx % 2 == 0 { amplitude } else { -amplitude };
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

#[test]
fn loopback_session_exchanges_media_status_and_controls() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("mở loopback listener");
    let addr = listener.local_addr().expect("đọc địa chỉ listener");

    let video_frames = vec![
        vec![0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x1F, 0x65, 0xAA],
        vec![0x00, 0x00, 0x00, 0x01, 0x41, 0x9A, 0x01, 0x02],
        vec![0x00, 0x00, 0x00, 0x01, 0x41, 0x9A, 0x03, 0x04],
    ];
    let audio_chunks = vec![build_pcm_chunk(8_192, 64), build_pcm_chunk(12_288, 64)];

    let later_commands = vec![
        ControlMessage::set_lens(CameraLens::Telephoto),
        ControlMessage::set_video_preset(VideoPreset::P1080_60),
        ControlMessage::set_audio(true, AudioMode::VoiceChat),
        ControlMessage::set_dim_screen(true),
        ControlMessage::RequestKeyframe,
    ];

    let server_video = video_frames.clone();
    let server_audio = audio_chunks.clone();
    let expected_count = later_commands.len() + 2;

    let server_handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("chấp nhận kết nối loopback");
        let _ = stream.set_nodelay(true);
        let mut reader = stream.try_clone().expect("nhân bản socket server");
        let _ = reader.set_read_timeout(Some(Duration::from_millis(100)));

        let hello = ControlMessage::Hello(HelloPayload {
            device_name: "iPhone E2E".to_string(),
            protocol_version: PROTOCOL_VERSION,
            app_version: "0.1.0".to_string(),
            available_lenses: CameraLens::ALL.to_vec(),
            active_lens: CameraLens::Wide,
            preset: VideoPreset::P1080_30,
            bitrate_bps: VideoPreset::P1080_30.default_bitrate_bps(),
            audio_enabled: true,
            audio_mode: AudioMode::Raw,
            audio_sample_rate: DEFAULT_AUDIO_SAMPLE_RATE,
            audio_channels: 1,
            orientation: StreamOrientation::LandscapeRight,
        });
        let status = ControlMessage::Status(StatusPayload {
            active_lens: CameraLens::Wide,
            preset: VideoPreset::P1080_30,
            fps: 30.0,
            bitrate_bps: 6_000_000,
            audio_enabled: true,
            audio_mode: AudioMode::Raw,
            dim_screen: false,
            focus_exposure_locked: false,
            orientation: StreamOrientation::LandscapeRight,
            dropped_frames: 0,
            battery_percent: Some(88),
            thermal_state: Some("nominal".to_string()),
        });

        let hello_frame = encode_control_frame(1, 0, &hello).expect("encode hello");
        write_frame(&mut stream, &hello_frame).expect("gửi hello");

        let status_frame = encode_control_frame(2, 1_000, &status).expect("encode status");
        write_frame(&mut stream, &status_frame).expect("gửi status");

        for (idx, payload) in server_video.into_iter().enumerate() {
            let flags = if idx == 0 {
                FLAG_KEYFRAME | FLAG_CONFIG
            } else {
                0
            };
            let seq = (idx as u32) + 1;
            let pts_us = (idx as u64) * 33_333;
            let header =
                PacketHeader::new(StreamKind::Video, Codec::H264AnnexB, flags, seq, pts_us, 0);
            let frame = PacketFrame::new(header, payload).expect("tạo video frame");
            write_frame(&mut stream, &frame).expect("gửi video frame");
        }

        for (idx, payload) in server_audio.into_iter().enumerate() {
            let seq = (idx as u32) + 1;
            let pts_us = (idx as u64) * 20_000;
            let header = PacketHeader::new(StreamKind::Audio, Codec::PcmS16Le, 0, seq, pts_us, 0);
            let frame = PacketFrame::new(header, payload).expect("tạo audio frame");
            write_frame(&mut stream, &frame).expect("gửi audio frame");
        }
        stream.flush().expect("flush media frames");

        let mut commands = Vec::with_capacity(expected_count);
        let deadline = Instant::now() + Duration::from_secs(2);
        while commands.len() < expected_count && Instant::now() < deadline {
            match read_frame(&mut reader) {
                Ok(frame) => {
                    if frame.header.kind != StreamKind::Control {
                        continue;
                    }
                    let msg =
                        ControlMessage::from_json_bytes(&frame.payload).expect("parse control");
                    if matches!(msg, ControlMessage::Hello(_)) {
                        continue;
                    }
                    commands.push(msg);
                }
                Err(err)
                    if err.kind() == io::ErrorKind::WouldBlock
                        || err.kind() == io::ErrorKind::TimedOut =>
                {
                    continue;
                }
                Err(_) => break,
            }
        }

        // Giữ kết nối mở cho tới khi client đọc xong và kiểm tra trạng thái Connected.
        (commands, stream)
    });

    let recorded_video = Arc::new(Mutex::new(Vec::new()));
    let recorded_audio = Arc::new(Mutex::new(Vec::new()));

    let mut config = SessionConfig::wifi(addr.to_string());
    config.auto_reconnect = false;
    config.reconnect_delay = Duration::from_millis(50);

    let initial = vec![
        ControlMessage::set_audio(false, AudioMode::VoiceChat),
        ControlMessage::set_lens(CameraLens::UltraWide),
    ];
    config.initial_controls = initial.clone();
    let expected_commands: Vec<_> = initial.into_iter().chain(later_commands.clone()).collect();

    let (controller, session_handle) = StreamSession::start(
        config,
        Box::new(MockVideoSink {
            packets: Arc::clone(&recorded_video),
        }),
        Box::new(MockAudioSink {
            packets: Arc::clone(&recorded_audio),
        }),
    );

    let wait_deadline = Instant::now() + Duration::from_secs(2);
    let ready_snapshot = loop {
        let snap = controller.snapshot();
        if snap.state == SessionState::Connected
            && snap.stats.video_packets == 3
            && snap.stats.audio_packets == 2
            && snap.remote_hello.is_some()
            && snap.remote_status.is_some()
        {
            break snap;
        }
        assert!(
            Instant::now() < wait_deadline,
            "hết thời gian chờ phiên nhận đủ media và status: {snap:?}"
        );
        thread::sleep(Duration::from_millis(10));
    };

    assert_eq!(ready_snapshot.state, SessionState::Connected);
    assert_eq!(ready_snapshot.stats.video_packets, 3);
    assert_eq!(ready_snapshot.stats.audio_packets, 2);
    assert!(ready_snapshot.stats.audio_level.peak > 0.0);
    assert_eq!(
        ready_snapshot
            .remote_hello
            .as_ref()
            .map(|h| h.device_name.as_str()),
        Some("iPhone E2E")
    );
    assert_eq!(
        ready_snapshot
            .remote_status
            .as_ref()
            .and_then(|s| s.battery_percent),
        Some(88)
    );
    assert_eq!(
        ready_snapshot
            .remote_status
            .as_ref()
            .and_then(|s| s.thermal_state.as_deref()),
        Some("nominal")
    );
    assert!(ready_snapshot.last_status.is_some());

    for cmd in &later_commands {
        controller
            .send_control(cmd.clone())
            .expect("gửi lệnh điều khiển tới mock iPhone");
    }

    let (received_commands, _kept_stream) = server_handle.join().expect("mock server thread join");
    assert_eq!(received_commands, expected_commands);

    let stop_start = Instant::now();
    controller.stop();
    session_handle.join().expect("session thread join");
    // Dừng phiên thì hai luồng phát/ghi xả hết phần còn lại.
    assert_eq!(*recorded_video.lock().expect("lock video"), video_frames);
    assert_eq!(*recorded_audio.lock().expect("lock audio"), audio_chunks);
    assert!(
        stop_start.elapsed() < Duration::from_secs(2),
        "dừng phiên mất quá lâu"
    );
    assert_eq!(controller.snapshot().state, SessionState::Stopped);
}
