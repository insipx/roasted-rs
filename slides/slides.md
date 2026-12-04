---
theme: default
title: roasted-rs
---

# Roasted-rs

### Learnings after trying to create an espresso machine that roasts me

### Andrew Plaza | Software Engineer at WebAI

Rust Unconf | December 2026

<!--
I am andrew plaza

last two months ive been working on.....

I'll leave some time for Q&A b/c im sure i left gaps, i made this presentation recently

want to keep it casual, if you have questions feel free to ask whenever
-->

---

# The Idea

- I like espresso.
- I like computers.
- I watch too much espresso-tube.
- Looking at charts can be boring.
- What if: Espresso could tell me what happened & what to do.

<!--
ADD THIS BULLET: STRONG, GOOD ESPRESSO MAKES WIFE HAPPY.

i liked making espresso
Try to sell the idea
- learnings about embassy
- learn embedded
- talk about what I will cover:
  - what i learend about embedded
  - things that surprised to me
  - where I want to go after this
- emphasize how this is rough around the edges
-->

---
layout: center
---

# Espresso Jarvis

<img src="/jarvis.jpg" alt="Gaggimate" />

---

# Demo

<div  class="flex justify-center mt-8">
<Youtube id="1wbUfOLrt6I" width="800" height="400"/>
</div>

<!--
Explain what I will cover:

First i'm going to give a short explanation of whats happening with the shot, before going into specific implementation details of Hardware, Embassy, DTLS, and Audio
-->

---

# What Happens

<ol class="shot-flow">
  <li>
    <strong>Shot Pull</strong>
    Once the shot is prepared, Gaggimate streams metrics over WebSockets.
  </li>
  <li v-click.fade-in>
    <strong>Store + Derive Features</strong>
 Derive shot frames, store frames in SQLite, and
    compute a shot summary of “features”.
  </li>
  <li v-click.fade-in>
    <strong>Get Feedback</strong>
Ask TWiL-LM what to do to improve the shot based on features.
  </li>
  <li v-click.fade-in>
    <strong>Synthesize speech</strong>
    Take feedback from TWiL and give to QwenTTS in order to generate audio in PCM format.
  </li>
  <li v-click.fade-in>
    <strong>Play it on Zippy</strong>
    Audio streams from Qwen and forwards to the UDP DTLS Sink.
    Zippy feeds the audio into DMA to play over the speaker.
  </li>
</ol>

<style>
.shot-flow {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 28px;
  margin: 5rem 0 0;
  padding: 0;
  list-style: none;
}

.shot-flow li {
  position: relative;
  margin: 0;
  padding: 14px 12px;
  border: 1px solid color-mix(in srgb, currentColor 25%, transparent);
  border-radius: 8px;
  background: color-mix(in srgb, currentColor 5%, transparent);
  font-size: 1rem;
  line-height: 1.4;
}

.shot-flow strong {
  display: block;
  margin-bottom: 8px;
}

.shot-flow li + li::before {
  position: absolute;
  content: '→';
  inset-inline-end: 100%;
  top: 50%;
  width: 28px;
  text-align: center;
  transform: translateY(-50%);
}
</style>

<!--
SHOT PULLED  GAGGIMATE STREAMS METRICS

SERVICE STORES AND DERIVES FEATURES

SERVICE ASKS LLM FOR FEEDBACK
QWEN SYNTHESIZES SPEECH
SERVICE SENDS AUDIO TO ZIPPY
-->

---

# Hardware

- ESP32-S3 (`512kKB` SRAM, `8MB` PSRAM, `16MB` Flash Memory)
  <img src="/audioboard.webp" alt="ESP32-S3 Audio Board" width="200" />

- Macbook M1 Pro (For running local models) for Qwen3-TTS and TWiL-LM

- Gaggimate
  <img src="/gaggimate.webp" alt="Gaggimate" width="200" />

<!--
Shoutout to the gaggimate team
you need to use the `espressif` toolchain to build
BOILer PRESSURE, PUCK FLOW, BOILER TEMPERATURE,
- This is my first embedded proj
- First i'm going to give a short explanation of whats happening with the shot, before going into specific implementation details of Hardware, Embassy, DTLS, and Audio
-->

---

# Design

```mermaid {scale: 0.85}
flowchart LR
  Gaggimate["Gaggimate"] -->|"WS<br/>shot telemetry"| Roasted["roasted-service"]
  Roasted -->|"TCP · Postcard (COBS)<br/>ZippyAction"| Zippy["Zippy"]
  Zippy -->|"TCP · Postcard (COBS)<br/>ZippyResponse"| Roasted
  Roasted <-->|"DTLS over UDP<br/>Mic and playback PCM"| Zippy
  Roasted <-->|"HTTP POST Shot metrics / feedback text"| Ollama["Ollama · TWiL"]
  Roasted <-->|"HTTP POST Text to Speech 24hz / PCM"| Qwen["Qwen3-TTS"]
```

<!--
Discuss the design

- Gaggimate Frames/WS Listener
- Embassy -- Tasks, Networking Abstractions, Sync
- esp-hal -- Peripherals, radio, i2c, i2s, WiFi, device primitives
- roasted-service - Listens to gaggimate & esp, stores shot telemetry in SQLite
  Database, computes simple shot features
- tokio for TCP/UDP, embassy-net for TCP/UDP on zippy, tokio-tungstenite for WS library, Postcard & COBS for data types
- dTLS
- commands/responses in Postcard with COBS framing, over TCP or UART
    - USB UART commands for various debugging/setup functions (WiFi/URL/etc)


QUESTION:

Why separate service + device? Why not just collect data on ESP32 and call AI APIs there?

- definitely something I'm looking into
- wanted something that I could store more shot data on and run faster shot analysis than an embedded device
-->

---

# What is Gaggimate

- Open-Source Project: GitHub: **jniebuhr/gaggimate**, Discord has 1K+ people
- Collects telemetry from an espresso machine
- Compatible with a bunch of machines.
- Community makes profiles for different machines, beans, shot types, etc.

<div  class="flex justify-center mt-8">
    <img src="/gm_profiles.png" alt="discord" width="350"/>
</div>

<!--
So many profiles!

- Explain gaggimate the project: add a PCB to your espresso machine
- access large community of modders
- compatible with a whole bunch of machines
- incredible amount of profiels
-->

---

# Collecting Data from Gaggimate

- `GaggimateState` and `ProcessStatus`types.
- `ProcessStatus` describes the current state of the machine: Brewing, Infusing,
  Standby, etc.
- Throws frames out as deltas.
- `GaggimateState` includes physical metric data at a point in time
  - `current_temperature`/`target_temperature`,
    `current_flow`/`current_pressure`/`current_weight`/`scale_connected`etc.
- Once the service finishes collecting metrics, `features` are derived.

---

# Features

```rust
#[derive(Debug, Serialize, Deserialize)]
pub struct ShotSummary {
    pub timing: Timing,
    pub brew_yield: BrewYield,
    pub pressure: Pressure,
    pub temperature: Temperature,
    pub flow: Flow,
}

/// temperature changes
#[derive(Debug, Serialize, Deserialize)]
pub struct Temperature {
    pub start: Option<f64>,
    pub change: Option<f64>,
}

impl Temperature {
    pub fn compute(set: &ShotSet) -> Self {
        let mut temperatures = set.shot_frames().map(|frame| frame.current_temperature);
        let start = temperatures.next();
        let change = start.zip(temperatures.last()).map(|(start, end)| end - start);
        Self { start, change }
    }
}
```

<!--
- Other Feature:
- Brew Yield (measured grams vs target grams)
- median pressure
- Flow at start vs at end
- all roles up to a single summary type given to LLM

FEATURES ARE DERIVED DATA
-->

---

# ESP-HAL Peripheral Setup

```rust
if let Err(e) = run()
    .spawner(spawner)
    .timer(peripherals.TIMG0)
    .cpu(peripherals.FROM_CPU_INTR0)
    .rw(uart) // uart task
    .db(db) // db task
    .hmac(peripherals.HMAC) // hmac for storage encryption
    .wifi(peripherals.WIFI) // WiFi radio peripheral
    .i2s(peripherals.I2S0)
    .i2c(peripherals.I2C0)
    .gpio10(peripherals.GPIO10) // clock for audio chip config
    .gpio11(peripherals.GPIO11) // register read/writes
    .gpio12(peripherals.GPIO12) // master clock for audio chips
    .gpio13(peripherals.GPIO13) // i2s bit clock
    .gpio14(peripherals.GPIO14) // audio frame & channel boundaries
    .gpio15(peripherals.GPIO15) // din (audio in)
    .gpio16(peripherals.GPIO16) // dout (audio out)
    .dma(peripherals.DMA_CH0) // DMA for audio
    .call()
    .await
{
    panic!("Zippy failed: {e:?}");
}
```

<!--
db is the storage mod
rw is uart



Channel Boundaries: (GPIO 14)
| Left 0 | Right 0 | Left 1 | Right 1 |
|----- frame 0 ----|----- frame 1 ----|


i2c: shared two-wire bus. Inter-Integrated Circuit. It’s a bus for communication between chips

i2s: streams pcm samples at a steady rate. I²S stands for Inter-IC Sound. Bus for sending digital audio between chips.
-->

---

# Embassy Task Setup/Design

```mermaid
flowchart LR
  CLI["UART input from CLI"] -->|Commands| Actions["Actions Dispatcher"]
  Runner["Embassy network stack runner"] --> Net["TCP and DTLS Networking"]
  Net -->|Commands| Actions
  Actions -->|InitWifi| WiFi["Scan/Join wifi networks"]
  Actions -->|Playback| Audio["I²S mic and speaker"]
  Net <-->|PCM queues| Audio
```

<!--
- tasks reminiscent of actors

- Explain each task in shallow detail from left to right

NETWORK_STACK_RUNNER: owns the network driver and polls smoltcp/ DHCP/TCP retransmission timers



i2s: Inter-Integrated Circuit Sound, streams audio data
i2c: Inter-Integrated Circuit configures audio chips registers (volume, gain, power mode)
-->

---

# Embassy

- No generics in task arguments.
- Tasks feel like actors
- Measurable ram footprint
- `async` lets peripherals run while other stuff happens.
  - EX: if the `zerocopy_channel` is full, microphone keeps recording to DMA (until
    get descriptor error DMA b/c DMA is full)
  - need to ensure DMA is drained or added to fast enough, depending on mic/playback

<!--
RAM footprint is printed out
-->

---

# Memory

<img src="/memory.png" alt="Memory Layout" width = "800"/>

<!--
| Address | Size | What it is |
| 0x3fcdb700 | 64 KiB | Reclaimed internal RAM added to the global heap |
| 0x3fc9ad38 | 36 KiB | Regular internal RAM added to the same global heap |
| 0x3fca5c00 | 7.5 KiB | I²S TX DMA buffer for speaker playback |
| 0x3fca3d9c | 7.5 KiB | I²S RX DMA buffer for microphone capture |
| 0x3fc9a978 | 960 B | DMA loop buffer for the speaker test tone |
-->

---

# Example: An Embassy Task

```rust
#[embassy_executor::task]
pub async fn bg_runner(mut runner: embassy_net::Runner<esp_radio::wifi::Interface, 'static>) {
    runner.run().await;
}
```

---

# Example: Spawning the Networking Tasks

```rust
// init wifi
let wifi_config = ControllerConfig::default().with_tx_queue_size(12).with_rx_queue_size(12);
let mut controller = esp_radio::wifi::WifiController::new(wifi, wifi_config)?;
controller.set_max_tx_power(60)?;
// spawn the WiFi controller task
spawner.spawn(net::wifi(controller, read_db.clone())?);
let driver = esp_radio::wifi::Interface::station();
let mut dhcp = embassy_net::DhcpConfig::default();
let hostname = heapless::String::try_from(crate::configuration::net::HOSTNAME).expect("static str");
dhcp.hostname = Some(hostname);
let config = Config::dhcpv4(dhcp);
let mut rng = Trng::try_new().expect("enabled rng source in main()");
let seed = rng.next_u64();
// `embassy_net::Stack` used to create sockets
let (stack, runner) = embassy_net::new(
    driver,
    config,
    NET_RESOURCES.init(embassy_net::StackResources::new()),
    seed,
);
// drive embassy networking with the background runner task
spawner.spawn(net::bg_runner(runner)?);
```

<!--
SPAWNING TASKS
-->

---

# Example: Another Embassy Task, WiFi

```rust
#[embassy_executor::task]
pub async fn wifi(mut controller: WifiController<'static>, db: DbReader<String>) {
    tracing::info!("starting WiFi controller");
    let args = Args { controller: &mut controller, db: &db, attempt: 0 };
    let (_, task) = {
        async |mut args| {
            let result = run(&mut args).await;
            args.attempt += 1;
            (args, result)
        }
    }
    .retry(ExponentialBuilder::default().without_max_times())
    .sleep(backon::EmbassySleeper)
    .context(args)
    .notify(|err: &anyhow::Error, dur: Duration| {
        tracing::info!("encountered `{err}` retrying after {dur:?}");
    })
    .await;
    // need to handle own errors in embassy tasks
    // this should not ever be hit, because of infinite retries
    if let Err(e) = task {
        panic!("unrecoverable error occured in WiFi task, {e}");
    }
}
```

---

# Command Data Format

- `ZippyAction` and `ZippyResponse`

- Over UART or TCP

- COBS (Consistent-Overhead-Byte-Stuffing) Framing

- `data-streams` crate handles common logic for `Stream`'s and `Sinks`'s

---

# An Action

```rust
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ZippyAction {
    #[default]
    SayHello,
    InitWifi(InitWifi),
    ListPorts,
    SetDaemonUrl(url::Url),
    Listen {
        uuid: [u8; 16],
    },
    Playback,
    EndPlayback {
        frames: usize,
    },
    Die,
    VolumeUp,
    VolumeDown,
}
```

<!--
- postcard is awesome
- commands framed with COBS, made things very easy
- used overy any protcol with AsyncRead/AsyncWrite
-->

---

# Global Events

```rust
static EVENTS: PubSubChannel<CriticalSectionRawMutex, Events, 10, 10, 2> = PubSubChannel::new();

// channel capacity, # of subscribers, # of publishers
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
```

<!--
Most events are subscribers


- actions task publishes
- audio task publishes (end listening event)
-->

---

# Event Handler Example

```rust
let mut subscriber = crate::eventbus::subscriber()?;
loop {
    if !args.is_retry() {
    // `next message_pure` waits for a published message and ignores any lag
    let _ = match subscriber.next_message_pure().await {
        Events::SetWiFi | Events::Start => (),
        _ => continue,
    };
    // ...
    // wifi setup
}
```

---

# Transport Protocols

- TCP on embedded (`tokio` vs. `smoltcp`) interfaces to stay DRY
- TCP on ESP32 and TCP on std is different, so need unifying implementation for
  Commands/Actions
- One Implementation over the `embeddeded_io_async` `Read` trait, which has
  adapters for tokio.
  - this way, `std` and `no_std` share the same Stream code

---

# Zippy Stream Shared Implementation

```rust
impl<'a, T: 'a> ZippyStream<'a, T>
where
    T: 'a,
    T: for<'de> serde::de::Deserialize<'de>,
{
    pub fn new_embedded<S>(s: S) -> Self
    where
        S: Read + 'a,
        <S as embedded_io_async::ErrorType>::Error: 'static,
    {
        let stream = InnerCobsStream::<S, T, 128>::new(s);
        Self { inner: Box::pin(stream.into_stream()) }
    }

    #[cfg(feature = "std")]
    pub fn new_tokio<Tk>(inner: Tk) -> Self
    where
        Tk: tokio::io::AsyncRead + Unpin + 'a,
    {
        let stream = embedded_io_adapters::tokio_1::FromTokio::new(inner);
        let stream = InnerCobsStream::<FromTokio<Tk>, T, 1024>::new(stream);
        Self { inner: Box::pin(stream.into_stream()) }
    }
}
```

<!--
- challenges using TCP on embedded and bare metal, and how to unite those

Uses the Tokio -> embedded_io_async adapter


Stream is generic over the types being sent over the wire, so can define streams of many
types that are COBS-encoded and compatible with tokio AsyncRead or embedded_io_async ::Read traits

On embedded, TcpSocket implements embedded_io `Read`

on std, tokio `TcpStream` implements AsyncRead



struct InnerCobsStream<S, T, const N: usize> {
    inner: S,
    buffer: [u8; N],
    accumulator: CobsAccumulator<256>,
    pending_len: usize,
    filled: usize,
    _marker: PhantomData<T>,
}

impl<S, T, const N: usize> InnerCobsStream<S, T, N> {
    fn new(inner: S) -> Self {
        Self {
            inner,
            buffer: [0u8; N],
            accumulator: CobsAccumulator::new(),
            pending_len: 0,
            filled: 0,
            _marker: PhantomData,
        }
    }
}

impl<S, T, const N: usize> InnerCobsStream<S, T, N>
where
    S: Read,
    <S as embedded_io_async::ErrorType>::Error: 'static,
    T: for<'de> serde::de::Deserialize<'de>,
{
    pub fn into_stream(self) -> impl Stream<Item = Result<T>> {
        futures_util::stream::try_unfold(self, |mut state| async move {
            let item = state.next_frame().await?;
            Ok(item.map(|i| (i, state)))
        })
    }

    async fn next_frame(&mut self) -> Result<Option<T>> {
        loop {
            let buffer = self.buffer.as_mut();
            if self.pending_len == 0 {
                self.filled = self
                    .inner
                    .read(buffer)
                    .await
                    .map_err(|e| DataStreamError::ReadFailed(format!("{:?}", e)))?;
            } else {
                self.filled = core::mem::take(&mut self.pending_len);
            }
            let ct = self.filled;
            // Finished reading input
            if ct == 0 {
                return Ok(None);
            }

            let buf = &self.buffer[..ct];
            let mut window = buf;

            'cobs: while !window.is_empty() {
                window = match self.accumulator.feed::<T>(window) {
                    FeedResult::Consumed => break 'cobs,
                    FeedResult::OverFull(new_wind) => new_wind,
                    FeedResult::DeserError(new_wind) => new_wind,
                    FeedResult::Success { data, remaining } => {
                        let len = remaining.len();
                        let start = ct - len;
                        self.buffer.copy_within(start..ct, 0);
                        self.pending_len = len;
                        return Ok(Some(data));
                    }
                };
            }
        }
    }
}
-->

---

# Transport Protocols: UDP

- For UDP, both server/client use `mbed-tls-rs-sys`, and Stream/Sink
  implementations are shared between `std` and `no_std`.

```rust
pub trait UdpSocket {
    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<Result<usize, core::io::Error>>;

    fn poll_send(&self, cx: &mut Context<'_>, buf: &[u8]) -> Poll<Result<usize, core::io::Error>>;

    fn poll_flush(&mut self, cx: &mut Context) -> Poll<Result<(), core::io::Error>>;
}
```

<!--
mbedtls-rs-sys on both no_std and std
-->

---

# DTLS 1.2

- The audio must be secure.
- mbedtls-rs-sys
  - dTLS is not really supported so mostly used the raw C api
- dTLS challenges: C FFI, handshakes, unsafe, raw pointers
  - Sink and Stream implementations
  - init with pubkey cert etc.
- public root certificate currently hardcoded in Rust

<!--
DTLS 1.2

mbedtls-rs-sys does not have dtls 1.3 implementation


DTLS was a fun one. i'm not sure why i decided to do it, other than that it would mean the audio was encrypted.
It's also interesting that DTLS 1.3 isn't supported at all by mbed, and the mbed rust bindings do not have DTLs at all. So I had to use the C library directly and do the handshake process etc. my self.


I'm guessing DTLS isn't super popular

I also think that TLS is a more fundamental piece of QUIC so my guess is that stuff like DTLS 1.3 maybe phased out? but i'm not expert in that area.

**hopefully recent crypto mania doesn't deem this useless**
-->

---
layout: center
---

# DTLS handshake

```mermaid {scale: 0.70}
---
config:
  sequence:
    mirrorActors: false
    height: 32
    messageMargin: 14
    noteMargin: 6
---
sequenceDiagram
  participant Z as Zippy (Embassy)
  participant D as Daemon (Tokio)

  Z->>D: ClientHello (ssl_handshake → send_callback)
  D->>D: Peek peer → new_server → ssl_read → recv_callback
  D-->>Z: HelloVerifyRequest (cookie)
  D->>D: Reset session and restore peer ID
  Z->>D: ClientHello + cookie
  D-->>Z: ServerHello + certificate flight
  Z->>D: Verify CA and hostname, then send key exchange + Finished
  D-->>Z: Server Finished (client handshake returns 0)
  Note over Z,D: recv_callback polls UDP Socket.<br/>set_delay and get_delay track retransmission.<br/>WANT_READ or WANT_WRITE → Pending until UDP or timer wake.
```

<!--
- timer allows Mbed TLS to detect lost packets and trigger retransmissions over unreliable networks like UDP.

- Handshake needs to be ordered, so DTLS handles retransmissions
-->

---

# DTLS Handshake

![wireshark](/dtls.png)

---
layout: center
---

# DTLS: Streams

```mermaid {scale: 0.60}
---
config:
  sequence:
    mirrorActors: false
    height: 32
    messageMargin: 12
    noteMargin: 6
---
sequenceDiagram
  participant T as Async task
  participant R as UdpDtlsSocket (Rust)
  participant C as Mbed TLS (C)
  participant U as UDP adapter (Rust)

  T->>R: Stream poll_next(cx)
  R->>C: Save waker, call ssl_read()
  C->>U: recv_callback → rebuild Context → poll_recv_from
  U-->>C: Datagram length or WANT_READ
  C-->>R: Plaintext or WANT_READ / WANT_WRITE
  R-->>T: Ready(audio), or poll_timer(cx) then Pending
  Note over T,U: UDP readiness or the DTLS timer wakes the task to poll again.
  Note over T,U: Sink: start_send queues a record. poll_ready → ssl_write → send_callback → poll_send_to.<br/>The same retry loop applies. poll_flush finishes the write, then flushes UDP.
```

<!--
- timer allows Mbed TLS to detect lost packets and trigger retransmissions over unreliable networks like UDP.

The recv_callback wakes the embassy executor when its got data ready to be read. the timer also wakes on a schedule

the timer is there so that DTLS has a chance to retry a handshake packet if the udp socket drops it or if the packet never arrives. its an extra point of redundancy

poll_timer is polled inline on a handshake, stream or sink


sink -> poll_ready if poll_ready wantread/write (ready to accept more data)

stream -> poll_next if mbedtls wantread/write

on embassy we have it easy and can use the `schedule_wake(deadline.as_ticks(), waker)` api, but as far as i saw tokio does not expose something like that so we need to manage the timer more manually


overall the dtls api can be improved, and i'd like to decouple the timer wakes from the dtls type. Further, we could make use of multiple wakers for stream/sink to make splitting the dtls udp type into stream/sink safe, which its currently not safe


want_{read/write} returned by rust callbacks



STREAM: UdpDtlSocket `poll` calls   `mbedtls_ssl_read`
-->

---
layout: center
---

# DTLS: Sinks

```mermaid {scale: 0.55}
---
config:
  sequence:
    mirrorActors: false
    height: 32
    messageMargin: 12
    noteMargin: 6
---
sequenceDiagram
  participant T as Async task
  participant R as UdpDtlsSocket (Rust)
  participant C as Mbed TLS (C)
  participant U as UDP adapter (Rust)

  T->>R: Sink poll_ready(cx) → wait for a free slot
  T->>R: start_send() copies header + PCM into pending_send
  T->>R: poll_flush(cx) → poll_ready(cx)
  R->>C: Save waker, call ssl_write()
  C->>U: send_callback → rebuild Context → poll_send_to
  U-->>C: Datagram length, or Pending mapped to WANT_WRITE
  C-->>R: Plaintext bytes written or WANT_READ / WANT_WRITE
  Note over T,U: WANT_READ / WANT_WRITE → keep record, poll_timer(cx), return Pending.<br/>UDP readiness or the DTLS timer wakes the task to retry.
  R->>U: Full write → clear pending_send, poll UDP flush
  U-->>R: Embassy waits for TX queue · Tokio returns Ready
  R-->>T: Ready after UDP flush
```

<!--
- `feed().await` waits for space and queues the new packet. `send().await` also flushes it.



The Sink calls `mbedtls_ssl_write` in `poll_ready`
poll_flush also polls the underlying UdpSocket to flush

UDP socket kept in context that is passed to C to be unpacked
-->

---

# Zippy Audio Packet

<figure class="audio-packet">
  <div class="packet-labels">
    <strong class="packet-header-label">Header · 3 bytes</strong>
    <strong>PCM payload · 960 bytes</strong>
  </div>
  <div class="packet-fields">
    <div class="packet-field">
      <span class="packet-offset">Bytes 0–1</span>
      <code class="packet-name">sequence</code>
      <span>u16</span>
      <span>for order</span>
    </div>
    <div class="packet-field">
      <span class="packet-offset">Byte 2</span>
      <code class="packet-name">stream_id</code>
      <span>u8</span>
      <span>0 = microphone </span> <span>1 = playback</span>
    </div>
    <div class="packet-field packet-payload">
      <span class="packet-offset">Bytes 3–962</span>
      <code class="packet-name">pcm</code>
      <span>Cow&lt;'a, [u8]&gt;</span>
      <span>480 mono samples</span><span>16-bit</span><span>48 kHz</span>
    </div>
  </div>
</figure>

<style>
.audio-packet {
  --packet-rule: color-mix(in srgb, currentColor 32%, transparent);
  margin: 4.5rem 0 0;
}

.packet-labels,
.packet-fields {
  display: grid;
  grid-template-columns: 1fr 1fr 2.15fr;
}

.packet-labels strong {
  margin: 0 0 10px;
  padding: 0 12px 6px;
  border-bottom: 2px solid var(--packet-rule);
}

.packet-header-label {
  grid-column: span 2;
}

.packet-fields {
  overflow: hidden;
  border: 1px solid var(--packet-rule);
  border-radius: 8px;
}

.packet-field {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 6px;
  padding: 16px;
  background: #818cf826;
}

.packet-field + .packet-field {
  border-left: 1px solid var(--packet-rule);
}

.packet-payload {
  background: #34d39926;
}

.packet-offset {
  font-size: 0.875rem;
}

.packet-name {
  margin: 2px 0 4px;
  font-size: 1.375rem;
  font-weight: 600;
}

.audio-packet figcaption {
  margin-top: 18px;
}
</style>

<!--
- Unwrapped by the network, ingest gets `audio chunk`, which just removes the `stream_id`
-->

---

# Audio

- Data buffer size: 10 frames, 963 bytes per frame
  - Need to ensure DMA is satisfied
- SRAM vs PSRAM
  - Use PSRAM for zerocopy_channel
  - Need to indicate allocator for PSRAM
  - Storing audio buffer in PSRAM gives more space to store audio while in
    transit
- All audio in one task, no bidirectional speech
- resampling woes (zippy plays at 48 KHz, Qwen gives 24 KHz)
- Network stalls, Qwen Stalls, DMA troubles

<!--
PSRAM allows memory growth if needed but I have stuck to 10 frames
which has worked out OK so far.

Underflowing DMA Buffer

Resampling: used a library called `rubato`

Allocator API is nightly or just recently stabilized (ESP32 toolchain is fork needs to catchup)
-->

---
layout: two-cols-header
---

# Storage

::left::

- Everything is cached in a B-tree.
- A `flush` function:
  - Serializes everything
  - Encrypts it with chacha20poly1305
  - Stores it in predetermined partition
- One DB task, DB type in a RwLock for access from elsewhere

::right::

<figure class="flash-map">
  <figcaption><strong>16 MiB onboard flash</strong> · schematic</figcaption>
  <div class="flash-row">
    <span class="flash-block" aria-hidden="true"></span>
    <span class="flash-offset">0x000000</span>
    <span>Bootloader and partition table</span>
    <span class="flash-size">36 KiB</span>
  </div>
  <div class="flash-row">
    <span class="flash-block" aria-hidden="true"></span>
    <span class="flash-offset">0x009000</span>
    <span>nvs · key-value storage</span>
    <span class="flash-size">16 KiB</span>
  </div>
  <div class="flash-row">
    <span class="flash-block" aria-hidden="true"></span>
    <span class="flash-offset">0x00D000</span>
    <span>otadata · boot slot selection</span>
    <span class="flash-size">8 KiB</span>
  </div>
  <div class="flash-row">
    <span class="flash-block" aria-hidden="true"></span>
    <span class="flash-offset">0x00F000</span>
    <span>phy_init · radio init data</span>
    <span class="flash-size">4 KiB</span>
  </div>
  <div class="flash-row">
    <span class="flash-block flash-app" aria-hidden="true"></span>
    <span class="flash-offset">0x010000</span>
    <span>ota_0 · firmware slot</span>
    <span class="flash-size">4 MiB</span>
  </div>
  <div class="flash-row">
    <span class="flash-block flash-app" aria-hidden="true"></span>
    <span class="flash-offset">0x410000</span>
    <span>ota_1 · firmware slot</span>
    <span class="flash-size">4 MiB</span>
  </div>
  <div class="flash-row">
    <span class="flash-block flash-secrets" aria-hidden="true"></span>
    <span class="flash-offset">0x810000</span>
    <strong>secrets · encrypted Zippy DB</strong>
    <span class="flash-size">32 KiB</span>
  </div>
  <div class="flash-row">
    <span class="flash-block flash-free" aria-hidden="true"></span>
    <span class="flash-offset">0x818000</span>
    <span>Unpartitioned</span>
    <span class="flash-size">7.91 MiB</span>
  </div>
</figure>

<style>
.flash-map {
  --flash-rule: color-mix(in srgb, currentColor 40%, transparent);
  margin: 0 0 0 16px;
  font-size: 0.875rem;
}

.flash-map figcaption {
  margin-bottom: 12px;
}

.flash-row {
  display: grid;
  grid-template-columns: 42px 20px 78px minmax(0, 1fr) auto;
  align-items: center;
  min-height: 35px;
}

.flash-row::before {
  content: '';
  grid-area: 1 / 2;
  border-top: 1px solid var(--flash-rule);
}

.flash-block {
  grid-area: 1 / 1;
  align-self: stretch;
  border: 1px solid var(--flash-rule);
  border-bottom: 0;
  background: var(--flash-fill, #94a3b84d);
}

.flash-row:last-child .flash-block {
  border-bottom: 1px solid var(--flash-rule);
}

.flash-app {
  --flash-fill: #818cf899;
}

.flash-secrets {
  --flash-fill: #34d399b3;
}

.flash-free {
  --flash-fill: transparent;
}

.flash-offset {
  padding-left: 6px;
  font-family: ui-monospace, monospace;
}

.flash-size {
  padding-left: 8px;
  white-space: nowrap;
}
</style>

<!--
B-Trees are ordered by key
 encrypted with chacha20poly1305
- key permanently flashed to esp32
- serialized with postcard
- encryption key lives on BLOCK0 of eFUSE


note on efuse
An eFuse is a one-time programmable bit built into the chip. Programming it is called burning it. On the ESP32-S3, a bit starts at 0 and can be permanently set to 1. It survives power loss and firmware reflashing.
-->

---

# What Surprised Me

- Long time to get feedback, would be nice to speed up.
- audio was surprisingly trickier than I thought
- we take a lot for granted in `std` land
- Once the hardware is setup, Embassy is a joy to use.

---

# Where is `roasted-rs` going from here?

- lots of polish to come
- OTA updates
- Conversation sequence
- ability to create custom profiles from speech
- ability to search for profiles others made online
- web (tui?) interface to analyze historic shots
- more trigger points (alarm when machine gets up to temperature)
- Display for Zippy, Zippy needs to banter more aggressively
- More fun TTS personality (nothing against Aiden)
- Type Update paths
- Experimenting with different models
- Reliability improvements

<!--
CAPITALIZE
-->

---
layout: center
---

# Q & A

---

# Further Information

- repository: https://github.com/insipx/roasted-rs
- slides: https://github.com/insipx/roasted-rs/slides
- follow my website & further progress: https://insipx.xyz
- Gaggimate: https://shop.gaggimate.eu

<!--
CAPITALIZE
-->

---

# Live Demo?
