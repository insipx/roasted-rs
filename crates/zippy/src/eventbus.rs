use anyhow::{Result, anyhow};
use embassy_sync::{
    blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex},
    pubsub::{PubSubChannel, publisher::Publisher, subscriber::Subscriber},
    signal::Signal,
    zerocopy_channel,
};
use static_cell::StaticCell;

use crate::audio::AudioChunk;

/// Global events which some tasks may want to react to
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Events {
    SetWiFi,
    SetDaemonUrl,
    Start,
    BeginListening {
        uuid: [u8; 16],
    },
    EndListening {
        uuid: [u8; 16],
        stream_id: u8,
        last_sequence_id: u16,
    },
    BeginOutput,
    EndOutput {
        frames: usize,
    },
    Die,
    /// Turn the volume up by 5
    VolumeUp,
    /// Turn the volume up by 5
    VolumeDown,
}

static EVENTS: PubSubChannel<CriticalSectionRawMutex, Events, 10, 10, 2> = PubSubChannel::new();

pub type EventPublisher = Publisher<'static, CriticalSectionRawMutex, Events, 10, 10, 2>;
pub type EventSubscriberRef<'a> = Subscriber<'a, CriticalSectionRawMutex, Events, 10, 10, 2>;
pub type EventSubscriber = EventSubscriberRef<'static>;

pub fn publisher() -> Result<EventPublisher> {
    // the error here is only publishers or subscribers max reached
    EVENTS.publisher().map_err(|_| anyhow!("max publishers reached in eventbus"))
}

pub fn subscriber() -> Result<EventSubscriber> {
    EVENTS.subscriber().map_err(|_| anyhow!("max subscribers reached in eventbus"))
}

/// Audio Ingest/Output ZeroCopy Channel
pub static INGEST: StaticCell<zerocopy_channel::Channel<'_, NoopRawMutex, AudioChunk>> =
    StaticCell::new();
pub static OUTPUT: StaticCell<zerocopy_channel::Channel<'_, NoopRawMutex, AudioChunk>> =
    StaticCell::new();

pub static PLAYBACK_END: Signal<CriticalSectionRawMutex, usize> = Signal::new();
