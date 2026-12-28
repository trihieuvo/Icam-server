use std::io::{self, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use icam_core::AudioSink;
use icam_protocol::{DEFAULT_AUDIO_SAMPLE_RATE, PacketHeader};

/// Tên sink ảo mặc định trên PipeWire/PulseAudio.
pub const DEFAULT_MIC_SINK_NAME: &str = "icam_mic_sink";

/// Tên micro ảo mặc định hiển thị cho các ứng dụng họp/ghi âm.
pub const DEFAULT_MIC_SOURCE_NAME: &str = "Icam_Microphone";

/// Nhãn mô tả micro ảo mặc định.
pub const DEFAULT_MIC_DESCRIPTION: &str = "Icam_Microphone";

/// Phần trăm khuếch đại micro mặc định (`100%` = `1x`: app iOS tự cân âm lượng giọng nói).
pub const DEFAULT_AUDIO_GAIN_PERCENT: u16 = 100;

/// Các mức khuếch đại micro gợi ý trên giao diện.
pub const AUDIO_GAIN_PRESETS: [u16; 4] = [100, 150, 200, 300];

const MIN_GAIN: f32 = 0.5;
const MAX_GAIN: f32 = 4.0;
const SOFT_LIMITER_KNEE: f32 = 0.85;
const PW_CAT_LATENCY_MS: u32 = 60;

/// Bộ điều khiển mức khuếch đại số (có soft-limiter) chia sẻ an toàn giữa UI và luồng audio.
#[derive(Clone, Debug)]
pub struct AudioGainControl {
    bits: Arc<AtomicU32>,
}

impl Default for AudioGainControl {
    fn default() -> Self {
        Self::from_percent(DEFAULT_AUDIO_GAIN_PERCENT)
    }
}

impl AudioGainControl {
    pub fn new(gain: f32) -> Self {
        let clamped = clamp_gain(gain);
        Self {
            bits: Arc::new(AtomicU32::new(clamped.to_bits())),
        }
    }

    pub fn from_percent(percent: u16) -> Self {
        Self::new(f32::from(percent) / 100.0)
    }

    pub fn gain(&self) -> f32 {
        f32::from_bits(self.bits.load(Ordering::Relaxed))
    }

    pub fn set_gain(&self, gain: f32) {
        self.bits
            .store(clamp_gain(gain).to_bits(), Ordering::Relaxed);
    }

    pub fn set_percent(&self, percent: u16) {
        self.set_gain(f32::from(percent) / 100.0);
    }
}

fn clamp_gain(gain: f32) -> f32 {
    if !gain.is_finite() {
        1.0
    } else {
        gain.clamp(MIN_GAIN, MAX_GAIN)
    }
}

/// Khuếch đại mẫu PCM 16-bit signed little-endian kèm bộ giới hạn mềm (`soft-knee limiter`)
/// để tăng độ rõ giọng nói mà không bị méo gắt khi nói to.
pub fn apply_pcm_gain_s16le(input: &[u8], gain: f32, out: &mut Vec<u8>) {
    out.clear();
    let effective_gain = clamp_gain(gain);
    if (effective_gain - 1.0).abs() < 0.001 {
        out.extend_from_slice(input);
        return;
    }

    out.reserve(input.len());
    let headroom = 1.0 - SOFT_LIMITER_KNEE;

    for pair in input.as_chunks::<2>().0 {
        let sample = i16::from_le_bytes([pair[0], pair[1]]);
        let normalized = f32::from(sample) / 32_768.0;
        let amplified = normalized * effective_gain;
        let abs = amplified.abs();
        let limited = if abs <= SOFT_LIMITER_KNEE {
            amplified
        } else {
            amplified.signum()
                * (SOFT_LIMITER_KNEE + headroom * ((abs - SOFT_LIMITER_KNEE) / headroom).tanh())
        };
        let scaled = (limited * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16;
        out.extend_from_slice(&scaled.to_le_bytes());
    }
}

/// Cấu hình micro ảo user-space trên PipeWire / PulseAudio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipeWireMicConfig {
    pub sink_name: String,
    pub source_name: String,
    pub description: String,
    pub sample_rate: u32,
    pub channels: u8,
}

impl Default for PipeWireMicConfig {
    fn default() -> Self {
        Self {
            sink_name: DEFAULT_MIC_SINK_NAME.to_string(),
            source_name: DEFAULT_MIC_SOURCE_NAME.to_string(),
            description: DEFAULT_MIC_DESCRIPTION.to_string(),
            sample_rate: DEFAULT_AUDIO_SAMPLE_RATE,
            channels: 1,
        }
    }
}

fn pulse_channel_map(channels: u8) -> &'static str {
    if channels <= 1 {
        "mono"
    } else {
        "front-left,front-right"
    }
}

/// Tham số `pactl` tạo null sink làm bộ đệm mono 48kHz cho micro ảo.
pub fn build_null_sink_args(config: &PipeWireMicConfig) -> Vec<String> {
    vec![
        "load-module".to_string(),
        "module-null-sink".to_string(),
        format!("sink_name={}", config.sink_name),
        format!("rate={}", config.sample_rate),
        format!("channels={}", config.channels),
        format!("channel_map={}", pulse_channel_map(config.channels)),
        format!("sink_properties=device.description={}", config.description),
    ]
}

/// Tham số `pactl` tạo remap source (`Icam_Microphone`) từ monitor của null sink.
pub fn build_remap_source_args(config: &PipeWireMicConfig) -> Vec<String> {
    let cmap = pulse_channel_map(config.channels);
    vec![
        "load-module".to_string(),
        "module-remap-source".to_string(),
        format!("master={}.monitor", config.sink_name),
        format!("source_name={}", config.source_name),
        format!("channels={}", config.channels),
        format!("master_channel_map={cmap}"),
        format!("channel_map={cmap}"),
        format!(
            "source_properties=device.description={}",
            config.description
        ),
    ]
}

/// Tham số `pw-cat` phát RAW PCM S16LE vào null sink với buffer 60ms chống đứt quãng TCP/USB.
pub fn build_pw_cat_args(config: &PipeWireMicConfig) -> Vec<String> {
    let mut args = vec![
        "--playback".to_string(),
        "--raw".to_string(),
        "--rate".to_string(),
        config.sample_rate.to_string(),
        "--channels".to_string(),
        config.channels.to_string(),
    ];
    if config.channels <= 1 {
        args.extend(["--channel-map".to_string(), "MONO".to_string()]);
    }
    args.extend([
        "--format".to_string(),
        "s16".to_string(),
        "--media-role".to_string(),
        "Communication".to_string(),
        "--target".to_string(),
        config.sink_name.clone(),
        format!("--latency={PW_CAT_LATENCY_MS}ms"),
        "-".to_string(),
    ]);
    args
}

/// Tham số dự phòng `pacat` nếu hệ thống thiếu `pw-cat`.
pub fn build_pacat_args(config: &PipeWireMicConfig) -> Vec<String> {
    vec![
        "--playback".to_string(),
        "--raw".to_string(),
        format!("--rate={}", config.sample_rate),
        format!("--channels={}", config.channels),
        "--format=s16le".to_string(),
        format!("--latency-msec={PW_CAT_LATENCY_MS}"),
        format!("--device={}", config.sink_name),
    ]
}

/// Đọc module ID trả về từ stdout của `pactl load-module`.
pub fn parse_pactl_module_id(stdout: &str) -> Result<u32, String> {
    stdout
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("không đọc được module ID từ pactl: {:?}", stdout.trim()))
}

/// Tìm ID của các module `Icam` cũ còn sót lại trong kết quả `pactl list short modules`.
pub fn parse_stale_module_ids(
    pactl_list_short_output: &str,
    sink_name: &str,
    source_name: &str,
) -> Vec<u32> {
    let sink_token = format!("sink_name={sink_name}");
    let master_token = format!("master={sink_name}.monitor");
    let source_token = format!("source_name={source_name}");
    let mut ids = Vec::new();

    for line in pactl_list_short_output.lines() {
        let mut cols = line.split_whitespace();
        let Some(id_str) = cols.next() else {
            continue;
        };
        let Some(module_name) = cols.next() else {
            continue;
        };
        let matches_icam = match module_name {
            "module-null-sink" => cols.any(|arg| arg == sink_token),
            "module-remap-source" => cols.any(|arg| arg == master_token || arg == source_token),
            _ => false,
        };
        if !matches_icam {
            continue;
        }
        if let Ok(id) = id_str.parse::<u32>() {
            ids.push(id);
        }
    }

    ids
}

/// Sink tạo micro ảo user-space trên PipeWire/PulseAudio và tự dọn dẹp khi `Drop`.
pub struct PipeWireMicSink {
    config: PipeWireMicConfig,
    module_ids: Vec<u32>,
    child: Child,
    stdin: Option<ChildStdin>,
    gain: AudioGainControl,
    scratch: Vec<u8>,
}

impl PipeWireMicSink {
    pub fn spawn(config: &PipeWireMicConfig) -> Result<Self, String> {
        Self::spawn_with_gain(config, AudioGainControl::default())
    }

    pub fn spawn_with_gain(
        config: &PipeWireMicConfig,
        gain: AudioGainControl,
    ) -> Result<Self, String> {
        cleanup_stale_modules(&config.sink_name, &config.source_name);

        let mut module_ids = Vec::with_capacity(2);

        let null_sink_id = run_pactl_load(&build_null_sink_args(config))?;
        module_ids.push(null_sink_id);

        match run_pactl_load(&build_remap_source_args(config)) {
            Ok(source_id) => module_ids.push(source_id),
            Err(err) => {
                unload_modules(&module_ids);
                return Err(err);
            }
        }

        ensure_unity_volume(&config.sink_name, &config.source_name);

        let mut child = spawn_pcm_player(config).inspect_err(|_| {
            unload_modules(&module_ids);
        })?;

        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            unload_modules(&module_ids);
            return Err("không mở được stdin của tiến trình âm thanh".to_string());
        };

        Ok(Self {
            config: config.clone(),
            module_ids,
            child,
            stdin: Some(stdin),
            gain,
            scratch: Vec::with_capacity(4096),
        })
    }

    pub fn source_name(&self) -> &str {
        &self.config.source_name
    }

    fn respawn_player(&mut self) -> Result<(), String> {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.flush();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();

        let mut child = spawn_pcm_player(&self.config)?;
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("không mở lại được stdin của tiến trình âm thanh".to_string());
        };
        self.child = child;
        self.stdin = Some(stdin);
        Ok(())
    }
}

impl AudioSink for PipeWireMicSink {
    fn write_pcm(&mut self, _header: &PacketHeader, payload: &[u8]) -> Result<(), String> {
        if payload.is_empty() {
            return Ok(());
        }

        let exited = matches!(self.child.try_wait(), Ok(Some(_)));
        if exited || self.stdin.is_none() {
            self.respawn_player()?;
        }

        apply_pcm_gain_s16le(payload, self.gain.gain(), &mut self.scratch);

        let write_result = match self.stdin.as_mut() {
            Some(stdin) => stdin.write_all(&self.scratch),
            None => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "stdin của tiến trình âm thanh đã đóng",
            )),
        };

        if let Err(err) = write_result {
            if err.kind() == io::ErrorKind::BrokenPipe {
                self.respawn_player()?;
                if let Some(stdin) = self.stdin.as_mut() {
                    stdin.write_all(&self.scratch).map_err(|retry_err| {
                        format!("lỗi ghi PCM vào micro ảo sau khi hồi phục: {retry_err}")
                    })?;
                }
                return Ok(());
            }
            return Err(format!("lỗi ghi PCM vào micro ảo: {err}"));
        }

        Ok(())
    }
}

impl Drop for PipeWireMicSink {
    fn drop(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.flush();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        unload_modules(&self.module_ids);
    }
}

/// Sink bọc `PipeWireMicSink` cho phép bật/tắt micro động giữa phiên mà không cần ngắt video.
pub struct LazyPipeWireMicSink {
    config: PipeWireMicConfig,
    gain: AudioGainControl,
    enabled: Arc<AtomicBool>,
    inner: Option<PipeWireMicSink>,
}

impl LazyPipeWireMicSink {
    pub fn new(
        config: PipeWireMicConfig,
        gain: AudioGainControl,
        enabled: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let inner = if enabled.load(Ordering::Relaxed) {
            Some(PipeWireMicSink::spawn_with_gain(&config, gain.clone())?)
        } else {
            None
        };
        Ok(Self {
            config,
            gain,
            enabled,
            inner,
        })
    }
}

impl LazyPipeWireMicSink {
    /// Chưa tạo micro ảo; sẽ tạo (và báo lỗi nếu có) khi gói tiếng đầu tiên tới.
    pub fn deferred(
        config: PipeWireMicConfig,
        gain: AudioGainControl,
        enabled: Arc<AtomicBool>,
    ) -> Self {
        Self {
            config,
            gain,
            enabled,
            inner: None,
        }
    }
}

impl AudioSink for LazyPipeWireMicSink {
    fn write_pcm(&mut self, header: &PacketHeader, payload: &[u8]) -> Result<(), String> {
        if !self.enabled.load(Ordering::Relaxed) {
            return Ok(());
        }
        if self.inner.is_none() {
            self.inner = Some(PipeWireMicSink::spawn_with_gain(
                &self.config,
                self.gain.clone(),
            )?);
        }
        if let Some(sink) = self.inner.as_mut() {
            sink.write_pcm(header, payload)?;
        }
        Ok(())
    }
}

fn ensure_unity_volume(sink_name: &str, source_name: &str) {
    for args in [
        ["set-sink-mute", sink_name, "0"],
        ["set-sink-volume", sink_name, "100%"],
        ["set-source-mute", source_name, "0"],
        ["set-source-volume", source_name, "100%"],
    ] {
        let _ = Command::new("pactl")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn run_pactl_load(args: &[String]) -> Result<u32, String> {
    let output = Command::new("pactl")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("không gọi được pactl: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("pactl load-module thất bại: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_pactl_module_id(&stdout)
}

fn cleanup_stale_modules(sink_name: &str, source_name: &str) {
    let Ok(output) = Command::new("pactl")
        .args(["list", "short", "modules"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stale_ids = parse_stale_module_ids(&stdout, sink_name, source_name);
    if !stale_ids.is_empty() {
        unload_modules(&stale_ids);
    }
}

fn unload_modules(module_ids: &[u32]) {
    for id in module_ids.iter().rev() {
        let _ = Command::new("pactl")
            .args(["unload-module", &id.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn spawn_pcm_player(config: &PipeWireMicConfig) -> Result<Child, String> {
    let pw_cat = Command::new("pw-cat")
        .args(build_pw_cat_args(config))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn();

    if let Ok(child) = pw_cat {
        return Ok(child);
    }

    Command::new("pacat")
        .args(build_pacat_args(config))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|err| format!("không chạy được pw-cat hoặc pacat: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_pactl_module_arguments() {
        let cfg = PipeWireMicConfig::default();
        assert_eq!(
            build_null_sink_args(&cfg),
            vec![
                "load-module",
                "module-null-sink",
                "sink_name=icam_mic_sink",
                "rate=48000",
                "channels=1",
                "channel_map=mono",
                "sink_properties=device.description=Icam_Microphone",
            ]
        );
        assert_eq!(
            build_remap_source_args(&cfg),
            vec![
                "load-module",
                "module-remap-source",
                "master=icam_mic_sink.monitor",
                "source_name=Icam_Microphone",
                "channels=1",
                "master_channel_map=mono",
                "channel_map=mono",
                "source_properties=device.description=Icam_Microphone",
            ]
        );
    }

    #[test]
    fn builds_pw_cat_and_pacat_arguments() {
        let cfg = PipeWireMicConfig::default();
        assert_eq!(
            build_pw_cat_args(&cfg),
            vec![
                "--playback",
                "--raw",
                "--rate",
                "48000",
                "--channels",
                "1",
                "--channel-map",
                "MONO",
                "--format",
                "s16",
                "--media-role",
                "Communication",
                "--target",
                "icam_mic_sink",
                "--latency=60ms",
                "-",
            ]
        );
        assert_eq!(
            build_pacat_args(&cfg),
            vec![
                "--playback",
                "--raw",
                "--rate=48000",
                "--channels=1",
                "--format=s16le",
                "--latency-msec=60",
                "--device=icam_mic_sink",
            ]
        );
    }

    #[test]
    fn parses_pactl_module_id_stdout() {
        assert_eq!(parse_pactl_module_id("42\n"), Ok(42));
        assert!(parse_pactl_module_id("Failure: error").is_err());
    }

    #[test]
    fn finds_only_stale_icam_module_ids() {
        let sample = "\
1\tmodule-device-restore
536870912\tmodule-null-sink\tsink_name=icam_mic_sink sink_properties=device.description=Icam_Microphone
536870913\tmodule-remap-source\tmaster=icam_mic_sink.monitor source_name=Icam_Microphone source_properties=device.description=Icam_Microphone
536870914\tmodule-null-sink\tsink_name=icam_mic_sink_other
536870915\tmodule-remap-source\tmaster=other.monitor source_name=Other_Mic
not_a_num\tmodule-null-sink\tsink_name=icam_mic_sink
536870916\tmodule-remap-source\tsource_name=Icam_Microphone
";
        let ids = parse_stale_module_ids(sample, DEFAULT_MIC_SINK_NAME, DEFAULT_MIC_SOURCE_NAME);
        assert_eq!(ids, vec![536_870_912, 536_870_913, 536_870_916]);
    }

    #[test]
    fn applies_pcm_gain_and_soft_limiter_without_overflow() {
        let mut input = Vec::new();
        for sample in [0i16, 4_000, -4_000, 20_000, -30_000] {
            input.extend_from_slice(&sample.to_le_bytes());
        }

        let mut passthrough = Vec::new();
        apply_pcm_gain_s16le(&input, 1.0, &mut passthrough);
        assert_eq!(passthrough, input);

        let mut boosted = Vec::new();
        apply_pcm_gain_s16le(&input, 2.0, &mut boosted);
        let samples: Vec<i16> = boosted
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(samples[0], 0);
        assert!((samples[1] - 8_000).abs() <= 2);
        assert!((samples[2] + 8_000).abs() <= 2);
        // 20_000 * 2.0 vượt ngưỡng 0.85 -> soft-limiter giữ mượt dưới đỉnh 32767.
        assert!(samples[3] > 27_800 && samples[3] < 32_767);
        assert!(samples[4] < -27_800 && samples[4] >= -32_768);
    }

    #[test]
    fn audio_gain_control_clamps_bounds() {
        let ctrl = AudioGainControl::new(10.0);
        assert_eq!(ctrl.gain(), MAX_GAIN);
        ctrl.set_gain(0.1);
        assert_eq!(ctrl.gain(), MIN_GAIN);
        ctrl.set_percent(200);
        assert!((ctrl.gain() - 2.0).abs() < 0.001);
        ctrl.set_gain(f32::NAN);
        assert_eq!(ctrl.gain(), 1.0);
    }
}
