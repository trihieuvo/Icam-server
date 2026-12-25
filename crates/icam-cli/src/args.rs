use icam_protocol::DEFAULT_PORT;

/// Các lệnh con của CLI `icam-server`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Doctor,
    Discover,
    Connect(ConnectArgs),
    Version,
    Help,
}

/// Tham số cho `icam-server connect`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectArgs {
    pub mode: ConnectMode,
    pub video_dev: Option<String>,
    pub no_audio: bool,
    pub no_video: bool,
}

/// Chế độ kết nối được chọn qua CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectMode {
    Wifi {
        addr: String,
    },
    Usb {
        serial: Option<String>,
        port: u16,
        iproxy: bool,
    },
}

/// Phân tích mảng đối số CLI (không bao gồm `argv[0]`).
pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Help);
    };

    match first {
        "doctor" => ensure_no_extra(&args[1..], Command::Doctor),
        "discover" => ensure_no_extra(&args[1..], Command::Discover),
        "version" | "--version" | "-V" => ensure_no_extra(&args[1..], Command::Version),
        "help" | "--help" | "-h" => Ok(Command::Help),
        "connect" => parse_connect(&args[1..]).map(Command::Connect),
        other => Err(format!(
            "lệnh không hợp lệ: '{other}' (dùng 'icam-server help' để xem cách dùng)"
        )),
    }
}

fn ensure_no_extra(rest: &[String], cmd: Command) -> Result<Command, String> {
    if let Some(extra) = rest.first() {
        return Err(format!("tham số thừa không được hỗ trợ: '{extra}'"));
    }
    Ok(cmd)
}

fn parse_connect(args: &[String]) -> Result<ConnectArgs, String> {
    let mut wifi: Option<String> = None;
    let mut usb = false;
    let mut serial: Option<String> = None;
    let mut port: u16 = DEFAULT_PORT;
    let mut iproxy = false;
    let mut video_dev: Option<String> = None;
    let mut no_audio = false;
    let mut no_video = false;

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--wifi" => {
                idx += 1;
                let value = args
                    .get(idx)
                    .ok_or_else(|| "thiếu địa chỉ sau --wifi".to_string())?;
                wifi = Some(value.clone());
            }
            "--usb" => {
                usb = true;
            }
            "--serial" => {
                idx += 1;
                let value = args
                    .get(idx)
                    .ok_or_else(|| "thiếu UDID sau --serial".to_string())?;
                serial = Some(value.clone());
            }
            "--port" => {
                idx += 1;
                let value = args
                    .get(idx)
                    .ok_or_else(|| "thiếu số cổng sau --port".to_string())?;
                port = value
                    .parse::<u16>()
                    .map_err(|_| format!("số cổng không hợp lệ: '{value}'"))?;
            }
            "--iproxy" => {
                iproxy = true;
            }
            "--video-dev" => {
                idx += 1;
                let value = args
                    .get(idx)
                    .ok_or_else(|| "thiếu đường dẫn sau --video-dev".to_string())?;
                video_dev = Some(value.clone());
            }
            "--no-audio" => {
                no_audio = true;
            }
            "--no-video" => {
                no_video = true;
            }
            other => {
                return Err(format!("cờ không hợp lệ cho connect: '{other}'"));
            }
        }
        idx += 1;
    }

    let mode = match (wifi, usb) {
        (Some(_), true) => {
            return Err("chỉ chọn một trong hai chế độ: --wifi hoặc --usb".to_string());
        }
        (Some(addr), false) => ConnectMode::Wifi { addr },
        (None, true) => ConnectMode::Usb {
            serial,
            port,
            iproxy,
        },
        (None, false) => {
            return Err("cần chỉ định --wifi <IP[:PORT]> hoặc --usb".to_string());
        }
    };

    Ok(ConnectArgs {
        mode,
        video_dev,
        no_audio,
        no_video,
    })
}

pub fn usage_text() -> &'static str {
    "\
Icam-server — Máy chủ Linux cho webcam & micro ảo từ iPhone

Cách dùng:
  icam-server doctor
  icam-server discover
  icam-server connect --wifi <IP[:PORT]> [--video-dev /dev/video2] [--no-audio] [--no-video]
  icam-server connect --usb [--serial <UDID>] [--port 54321] [--iproxy] [--video-dev /dev/video2] [--no-audio] [--no-video]
  icam-server version
  icam-server help
"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_wifi_connect_command() {
        let cmd = parse_args(&to_strings(&[
            "connect",
            "--wifi",
            "192.168.1.25:54321",
            "--video-dev",
            "/dev/video2",
            "--no-audio",
        ]))
        .expect("parse wifi");

        assert_eq!(
            cmd,
            Command::Connect(ConnectArgs {
                mode: ConnectMode::Wifi {
                    addr: "192.168.1.25:54321".to_string(),
                },
                video_dev: Some("/dev/video2".to_string()),
                no_audio: true,
                no_video: false,
            })
        );
    }

    #[test]
    fn parses_usb_connect_command() {
        let cmd = parse_args(&to_strings(&[
            "connect",
            "--usb",
            "--serial",
            "00008110-ABCD",
            "--port",
            "54321",
            "--iproxy",
        ]))
        .expect("parse usb");

        assert_eq!(
            cmd,
            Command::Connect(ConnectArgs {
                mode: ConnectMode::Usb {
                    serial: Some("00008110-ABCD".to_string()),
                    port: 54321,
                    iproxy: true,
                },
                video_dev: None,
                no_audio: false,
                no_video: false,
            })
        );
    }

    #[test]
    fn parses_simple_subcommands_and_rejects_conflicts() {
        assert_eq!(parse_args(&to_strings(&["doctor"])), Ok(Command::Doctor));
        assert_eq!(
            parse_args(&to_strings(&["discover"])),
            Ok(Command::Discover)
        );
        assert_eq!(parse_args(&to_strings(&["version"])), Ok(Command::Version));
        assert_eq!(parse_args(&[]), Ok(Command::Help));
        assert!(parse_args(&to_strings(&["connect", "--wifi", "1.2.3.4", "--usb"])).is_err());
        assert!(parse_args(&to_strings(&["connect"])).is_err());
        assert!(parse_args(&to_strings(&["unknown"])).is_err());
    }
}
