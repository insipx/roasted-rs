# gm-mock

> **NOTE** This crate is almost entirely AI-generated. Its purpose is to make
> iterations on the `daemon` and `zippy` parts of the project faster. For
> instance, using this mock WS server avoids pulling an espresso shot in real
> life. Unfortunately, I am unable to stomach the sheer amount of espresso
> required to make this codebase into a reliable product without GM-mock.
> GM-mock is a fairly standard REST API server built with `warp` and a WS server
> that emulates Gaggimates' own WS endpoint.

Replay deterministic Gaggimate shots over a local WebSocket. Run from the
workspace root.

```sh
cargo run -p gm-mock
```

Point the daemon at `ws://127.0.0.1:8090/ws` with its `-g` flag. With the
current daemon, connect Zippy and wait for the daemon to log that it connected
to Gaggimate before triggering a shot.

```sh
curl http://127.0.0.1:8090/shots
curl -X POST http://127.0.0.1:8090/shots/balanced
curl -X POST 'http://127.0.0.1:8090/shots/slow?speed=realtime'
```

| Preset     | Infusion | Extraction | Final weight |
| ---------- | -------: | ---------: | -----------: |
| `balanced` |      5 s |       25 s |         36 g |
| `fast`     |      5 s |       13 s |         36 g |
| `slow`     |      5 s |       35 s |         28 g |

Each shot sends one telemetry sample per simulated second. The default
`speed=fast` sends a frame every 10 ms. Use `speed=realtime` to follow the
simulated timestamps.

The POST returns HTTP 202 once the replay is accepted or HTTP 409 if a shot is
already playing or no WebSocket client is connected. A client that connects
mid-shot gets idle status and starts with the next shot.

Use `--bind ADDRESS:PORT` to change the listening address.
