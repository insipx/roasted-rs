use std::{path::PathBuf, str::FromStr};

use color_eyre::{
    Report, Result,
    eyre::{WrapErr, bail},
};
use dialoguer::Password;
use lexopt::{Parser, prelude::*};
use roasted_types::zippy::{InitWifi, ZippyAction};

fn err(name: &str) -> String {
    format!("failed to parse argument `{name}`")
}

#[derive(Clone, Debug, Default)]
pub struct Args {
    pub device: Option<PathBuf>,
    pub action: ZippyAction,
}

/// The CLI Action for lexopt. Must reflect [`ZippyAction`].
#[derive(Clone, Debug, PartialEq, Eq, Default)]
enum Command {
    #[default]
    SayHello,
    /// Give zippy a WiFi network to connect to
    InitWifi,
    /// List available ports
    ListPorts,
    /// Set the URL for the roasted-rs daemon
    SetDaemonUrl,
    /// Listen for audio
    Listen,
    /// tell zippy to stop
    Die,
    /// Turn volume up by 5
    VolumeUp,
    /// Turn volume down by 5
    VolumeDown,
}

impl FromStr for Command {
    type Err = Report;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.to_ascii_lowercase();
        match s.as_str() {
            "sayhello" | "hello" | "say-hello" | "say_hello" => Ok(Self::SayHello),
            "init_wifi" | "init-wifi" | "initwifi" | "wifi" => Ok(Self::InitWifi),
            "set_daemon_url" | "set-daemon-url" | "setdaemonurl" => Ok(Self::SetDaemonUrl),
            "list_ports" | "list-ports" | "listports" | "ports" => Ok(Self::ListPorts),
            "listen" => Ok(Self::Listen),
            "die" => Ok(Self::Die),
            "volumeup" | "volume_up" | "volume-up" => Ok(Self::VolumeUp),
            "volumedown" | "volume_down" | "volume-down" => Ok(Self::VolumeDown),
            _ => bail!("unknown command: `{}` for `ZippyAction`", s),
        }
    }
}

fn parse_wifi(parser: &mut Parser) -> Result<ZippyAction> {
    let mut ssid = None;

    while let Some(args) = parser.next()? {
        match args {
            Short('s') | Long("ssid") => {
                ssid = Some(parser.value()?.parse().wrap_err(err("ssid"))?);
            }
            Short('h') | Long("help") => {
                println!("Usage: zippy-cli [-d|--device STRING] init-wifi [-s|--ssid=STRING]");
                std::process::exit(0);
            }
            _ => bail!(args.unexpected()),
        }
    }

    let Some(ssid) = ssid else {
        bail!("`ssid` must be specified with `-s` or `--ssid`");
    };

    let password =
        Password::new().with_prompt("Wi-Fi password").allow_empty_password(true).interact()?;

    Ok(ZippyAction::InitWifi(InitWifi::builder().ssid(ssid).password(password).build()))
}

fn parse_durl(parser: &mut Parser) -> Result<ZippyAction> {
    let mut url = None;

    while let Some(args) = parser.next()? {
        match args {
            Short('u') | Long("url") => {
                url = Some(parser.value()?.parse().wrap_err(err("url"))?);
            }
            Short('h') | Long("help") => {
                println!("Usage: zippy-cli [-d|--device STRING] set-daemon-url [-u|--url=URL]");
                std::process::exit(0);
            }
            _ => bail!(args.unexpected()),
        }
    }

    let Some(url) = url else {
        bail!("`url` must be specified with `-u` or `--url`");
    };

    Ok(ZippyAction::SetDaemonUrl(url))
}

pub fn parse_args() -> Result<Args> {
    let mut parser = lexopt::Parser::from_env();

    let mut device: Option<PathBuf> = None;
    let mut action = None;
    while let Some(arg) = parser.next()? {
        match arg {
            Short('d') | Long("device") => {
                device = Some(parser.value()?.parse().wrap_err(err("device"))?);
            }
            Value(val) => {
                let cmd = Command::from_str(&val.string()?)?;
                action = match cmd {
                    Command::SayHello => Some(ZippyAction::SayHello),
                    Command::InitWifi => Some(parse_wifi(&mut parser)?),
                    Command::ListPorts => Some(ZippyAction::ListPorts),
                    Command::SetDaemonUrl => Some(parse_durl(&mut parser)?),
                    Command::Listen => Some(ZippyAction::Listen { uuid: [0; 16] }),
                    Command::Die => Some(ZippyAction::Die),
                    Command::VolumeUp => Some(ZippyAction::VolumeUp),
                    Command::VolumeDown => Some(ZippyAction::VolumeDown),
                };
                break;
            }
            Short('h') | Long("help") => {
                println!(
                    "Usage: zippy-cli [-d|--device=FILE [SayHello|InitWifi|SetDaemonUrl|ListPorts|Listen|Die|VolumeUp|VolumeDown]"
                );
                std::process::exit(0);
            }
            _ => bail!(arg.unexpected()),
        }
    }

    let action = action.unwrap_or(ZippyAction::SayHello);

    Ok(Args { device, action })
}
