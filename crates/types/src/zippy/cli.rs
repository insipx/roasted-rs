use alloc::string::String;

use bon::Builder;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

// if gonig to add a fn to set hostname, make sure to check bounds (max 32char)

/// Possible actions to configure/interact with Zippy over a USB Serial interface
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ZippyAction {
    /// Just say hello
    #[default]
    SayHello,
    /// Initiate wifi sequence
    InitWifi(InitWifi),
    /// List available ports
    ListPorts,
    /// set the url of the roasted-rs service
    SetDaemonUrl(url::Url),
    /// Listen for audio
    Listen {
        /// Shot UUID bytes, or the nil UUID for a manual capture.
        uuid: [u8; 16],
    },
    /// Playback audio.
    Playback,
    /// End audio playback
    EndPlayback {
        /// specifies total number of audio frames in playback payload
        frames: usize,
    },
    /// tell zippy to stop
    Die,
    /// Turn the volume up by 5
    VolumeUp,
    /// Turn the volume down by 5
    VolumeDown,
}

impl core::fmt::Display for ZippyAction {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            ZippyAction::SayHello => write!(f, "SayHello"),
            ZippyAction::InitWifi(_) => write!(f, "InitWifi"),
            ZippyAction::ListPorts => write!(f, "ListPorts"),
            ZippyAction::SetDaemonUrl(_) => write!(f, "SetDaemonUrl"),
            ZippyAction::Listen { .. } => write!(f, "Listen"),
            ZippyAction::Playback => write!(f, "Playback"),
            ZippyAction::EndPlayback { .. } => write!(f, "EndPlayback"),
            ZippyAction::Die => write!(f, "Die"),
            ZippyAction::VolumeUp => write!(f, "VolumeUp"),
            ZippyAction::VolumeDown => write!(f, "VolumeDown"),
        }
    }
}

/// Initializing Wifi
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Zeroize, Clone, Builder)]
pub struct InitWifi {
    /// Wifi Name
    pub ssid: String,
    /// Wifi password
    pub password: String,
}

/// A response from Zippy
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ZippyResponse {
    /// Zippy has nothing else to say
    #[default]
    End,
    /// Zippy encountered an error
    ErrorMessage(String),
    /// Bounded UTF-8 Message
    Message(String),
    /// Zippy has Stopped listening to audio
    EndListening {
        /// UUID from the corresponding [`ZippyAction::Listen`] action.
        uuid: [u8; 16],
        /// Id of the stream which ended
        stream_id: u8,
        /// last sequence_id of the stream
        last_sequence_id: u16,
    },
    /// Zippy is shutting down (stop udp/tcp streams)
    Die,
}
