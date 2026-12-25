use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};

use icam_core::AudioSink;
use icam_protocol::{DEFAULT_AUDIO_SAMPLE_RATE, PacketHeader};

/// Tên sink ảo mặc định trên PipeWire/PulseAudio.
pub const DEFAULT_MIC_SINK_NAME: &str = "icam_mic_sink";

/// Tên micro ảo mặc định hiển thị cho các ứng dụng họp/ghi âm.
pub const DEFAULT_MIC_SOURCE_NAME: &str = "Icam_Microphone";

/// Nhãn mô tả micro ảo mặc định.
pub const DEFAULT_MIC_DESCRIPTION: &str = "Icam_Microphone";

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

/// Tham số `pactl` tạo null sink làm bộ đệm cho micro ảo.
pub fn build_null_sink_args(config: &PipeWireMicConfig) -> Vec<String> {
    vec![
        "load-module".to_string(),
        "module-null-sink".to_string(),
        format!("sink_name={}", config.sink_name),
        format!("sink_properties=device.description={}", config.description),
    ]
}

/// Tham số `pactl` tạo remap source (`Icam_Microphone`) từ monitor của null sink.
pub fn build_remap_source_args(config: &PipeWireMicConfig) -> Vec<String> {
    vec![
        "load-module".to_string(),
        "module-remap-source".to_string(),
        format!("master={}.monitor", config.sink_name),
        format!("source_name={}", config.source_name),
        format!(
            "source_properties=device.description={}",
            config.description
        ),
    ]
}

/// Tham số `pw-cat` phát RAW PCM S16LE vào null sink.
pub fn build_pw_cat_args(config: &PipeWireMicConfig) -> Vec<String> {
    vec![
        "--playback".to_string(),
        "--raw".to_string(),
        "--rate".to_string(),
        config.sample_rate.to_string(),
        "--channels".to_string(),
        config.channels.to_string(),
        "--format".to_string(),
        "s16".to_string(),
        "--target".to_string(),
        config.sink_name.clone(),
        "--latency=20ms".to_string(),
        "-".to_string(),
    ]
}

/// Tham số dự phòng `pacat` nếu hệ thống thiếu `pw-cat`.
pub fn build_pacat_args(config: &PipeWireMicConfig) -> Vec<String> {
    vec![
        "--playback".to_string(),
        "--raw".to_string(),
        format!("--rate={}", config.sample_rate),
        format!("--channels={}", config.channels),
        "--format=s16le".to_string(),
        "--latency-msec=20".to_string(),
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
    module_ids: Vec<u32>,
    child: Child,
    stdin: Option<ChildStdin>,
    source_name: String,
}

impl PipeWireMicSink {
    pub fn spawn(config: &PipeWireMicConfig) -> Result<Self, String> {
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
            module_ids,
            child,
            stdin: Some(stdin),
            source_name: config.source_name.clone(),
        })
    }

    pub fn source_name(&self) -> &str {
        &self.source_name
    }
}

impl AudioSink for PipeWireMicSink {
    fn write_pcm(&mut self, _header: &PacketHeader, payload: &[u8]) -> Result<(), String> {
        if payload.is_empty() {
            return Ok(());
        }
        let Some(stdin) = self.stdin.as_mut() else {
            return Err("luồng ghi âm thanh đã đóng".to_string());
        };
        stdin
            .write_all(payload)
            .map_err(|err| format!("lỗi ghi PCM vào micro ảo: {err}"))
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
                "--format",
                "s16",
                "--target",
                "icam_mic_sink",
                "--latency=20ms",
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
                "--latency-msec=20",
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
}
