use std::time::Duration;

use roasted_types::ws::gaggimate::{
    ElapsedMs, Message as GaggimateMessage, Patch, ProcessPhase, ProcessStatus, Status,
};
use tokio::{net::TcpStream, task::JoinHandle, time::timeout};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::*;

const TEST_TIMEOUT: Duration = Duration::from_secs(3);
type ClientSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct TestServer {
    addr: SocketAddr,
    client: reqwest::Client,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mock = Mock::new().unwrap();
        let shutdown = mock.shutdown.clone();
        let task = tokio::spawn(serve(listener, mock));
        let client = reqwest::Client::builder().timeout(TEST_TIMEOUT).no_proxy().build().unwrap();
        Self { addr, client, shutdown, task }
    }

    async fn subscribe(&self) -> ClientSocket {
        let (mut ws, _) = timeout(TEST_TIMEOUT, connect_async(format!("ws://{}/ws", self.addr)))
            .await
            .unwrap()
            .unwrap();
        assert!(!process(&next_status(&mut ws).await).is_active());
        ws
    }

    async fn post(&self, path: &str) -> reqwest::Response {
        self.client.post(format!("http://{}/shots/{path}", self.addr)).send().await.unwrap()
    }

    async fn stop(self) {
        self.shutdown.cancel();
        timeout(TEST_TIMEOUT, self.task).await.unwrap().unwrap();
    }
}

async fn next_status(ws: &mut ClientSocket) -> Status {
    let message = timeout(TEST_TIMEOUT, ws.next()).await.unwrap().unwrap().unwrap();
    assert!(message.is_text());
    match serde_json::from_str(message.to_text().unwrap()).unwrap() {
        GaggimateMessage::Status(status) => *status,
        other => panic!("expected evt:status, got {other:?}"),
    }
}

fn process(status: &Status) -> &ProcessStatus {
    match &status.process {
        Patch::Value(process) => process,
        other => panic!("expected a process snapshot, got {other:?}"),
    }
}

#[tokio::test]
async fn all_presets_send_complete_shots_over_websocket() {
    let server = TestServer::start().await;
    let presets = server
        .client
        .get(format!("http://{}/shots", server.addr))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Vec<String>>()
        .await
        .unwrap();
    assert_eq!(presets, ["balanced", "fast", "slow"]);

    let mut ws = server.subscribe().await;
    for (preset, duration_secs, weight) in
        [("balanced", 30, 36.0), ("fast", 18, 36.0), ("slow", 40, 28.0)]
    {
        let response = server.post(preset).await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(
            response.json::<serde_json::Value>().await.unwrap(),
            serde_json::json!({ "preset": preset, "speed": "fast" })
        );

        for second in 0..=duration_secs {
            let status = next_status(&mut ws).await;
            let process = process(&status);
            let phase = if second < 5 { ProcessPhase::Infusion } else { ProcessPhase::Brew };
            assert!(process.is_active());
            assert_eq!(process.phase, Some(phase));
            assert_eq!(process.elapsed_ms, Some(ElapsedMs(second * 1_000)));
            assert_eq!(status.scale_connected, Patch::Value(true));
            if second == duration_secs {
                assert_eq!(status.current_weight, Patch::Value(weight));
            }
        }
        let done = next_status(&mut ws).await;
        assert!(!process(&done).is_active());
        assert_eq!(process(&done).elapsed_ms, Some(ElapsedMs(duration_secs * 1_000)));
        assert_eq!(done.current_weight, Patch::Value(weight));
    }
    server.stop().await;
}

#[tokio::test]
async fn trigger_requires_a_valid_request_and_a_subscriber() {
    let server = TestServer::start().await;
    assert_eq!(server.post("unknown").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(server.post("balanced?speed=unknown").await.status(), StatusCode::BAD_REQUEST);
    assert_eq!(server.post("balanced").await.status(), StatusCode::CONFLICT);

    let mut ws = server.subscribe().await;
    assert_eq!(server.post("balanced?speed=realtime").await.status(), StatusCode::ACCEPTED);
    assert!(process(&next_status(&mut ws).await).is_active());
    assert_eq!(server.post("slow").await.status(), StatusCode::CONFLICT);
    server.stop().await;
}

#[tokio::test]
async fn late_subscriber_gets_the_next_complete_shot() {
    let server = TestServer::start().await;
    let mut first = server.subscribe().await;
    assert_eq!(server.post("slow").await.status(), StatusCode::ACCEPTED);
    assert!(process(&next_status(&mut first).await).is_active());
    let mut late = server.subscribe().await;

    while process(&next_status(&mut first).await).is_active() {}
    assert!(timeout(Duration::from_millis(25), late.next()).await.is_err());

    assert_eq!(server.post("fast").await.status(), StatusCode::ACCEPTED);
    let status = next_status(&mut late).await;
    assert!(process(&status).is_active());
    assert_eq!(process(&status).elapsed_ms, Some(ElapsedMs(0)));
    server.stop().await;
}

#[tokio::test(start_paused = true)]
async fn both_speeds_preserve_frames_and_use_their_own_schedule() {
    let mock = Mock::new().unwrap();
    let frames = Preset::Fast.frames().unwrap();
    for (speed, step) in
        [(Speed::Fast, Duration::from_millis(10)), (Speed::Realtime, Duration::from_secs(1))]
    {
        let mut receiver = mock.frames.subscribe();
        let play = tokio::spawn({
            let mock = mock.clone();
            let frames = frames.clone();
            async move { mock.play(frames, speed).await }
        });
        let first = receiver.recv().await.unwrap();
        assert_eq!(first.text, frames[0].text);
        let start = Instant::now();
        for expected in &frames[1..frames.len() - 1] {
            let frame = receiver.recv().await.unwrap();
            assert_eq!(frame.text, expected.text);
        }
        let last_active_time = Instant::now();
        assert_eq!(receiver.recv().await.unwrap().text, frames.last().unwrap().text);
        assert_eq!(last_active_time - start, step * 18);
        let terminal_delay = match speed {
            Speed::Fast => step,
            Speed::Realtime => Duration::ZERO,
        };
        assert_eq!(last_active_time.elapsed(), terminal_delay);
        play.await.unwrap();
    }
}
