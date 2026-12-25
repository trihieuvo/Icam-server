//! Tích hợp Linux cho `Icam-server`: kiểm tra môi trường, `v4l2loopback` qua `ffmpeg`,
//! và micro ảo `PipeWire` qua `pactl` + `pw-cat`/`pacat`.

mod audio;
mod doctor;
mod video;

pub use audio::{
    AUDIO_GAIN_PRESETS, AudioGainControl, DEFAULT_AUDIO_GAIN_PERCENT, DEFAULT_MIC_DESCRIPTION,
    DEFAULT_MIC_SINK_NAME, DEFAULT_MIC_SOURCE_NAME, LazyPipeWireMicSink, PipeWireMicConfig,
    PipeWireMicSink, apply_pcm_gain_s16le, build_null_sink_args, build_pacat_args,
    build_pw_cat_args, build_remap_source_args, parse_pactl_module_id, parse_stale_module_ids,
};
pub use doctor::{
    CheckItem, CheckStatus, EnvironmentReport, find_video_devices, format_report,
    is_v4l2loopback_loaded, probe_environment, select_default_video_device,
};
pub use video::{
    PreviewConfig, PreviewFrame, PreviewFrameSlot, V4l2Config, V4l2FfmpegSink, VideoInputCodec,
    build_ffmpeg_args, read_preview_stream,
};
