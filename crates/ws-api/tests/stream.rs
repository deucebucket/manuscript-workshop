//! The live stream (plan Review Focus 3): replay from `Last-Event-ID`, then
//! live, with every event delivered exactly once and in order.
mod common;

use axum::body::{Body, BodyDataStream};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use common::*;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::time::Duration;
use ws_core::{Author, Event};

/// Longest wait for something the stream owes the client.
const WAIT: Duration = Duration::from_secs(20);

/// One SSE message: `id`, `event` and the `data` parsed as JSON.
#[derive(Debug)]
struct Message {
    id: i64,
    kind: String,
    data: Value,
}

struct Client {
    body: BodyDataStream,
    buf: String,
}

impl Client {
    /// Open `/api/stream`; `last` is sent as `Last-Event-ID`.
    async fn connect(router: Router, auth: (&str, &str), last: Option<i64>) -> Client {
        let mut req = Request::get("/api/stream").header(header::HOST, DEFAULT_HOST).header(auth.0, auth.1);
        if let Some(last) = last {
            req = req.header("Last-Event-ID", last.to_string());
        }
        let res = tower::ServiceExt::oneshot(router, req.body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "text/event-stream");
        Client { body: res.into_body().into_data_stream(), buf: String::new() }
    }

    async fn browser(fx: &Fixture, last: Option<i64>) -> Client {
        Client::connect(fx.browser(), (LOGIN_HEADER, LOGIN), last).await
    }

    /// The next frame as sent, keep-alive comments included.
    async fn frame(&mut self) -> String {
        tokio::time::timeout(WAIT, self.read_frame()).await.expect("no frame in time")
    }

    async fn read_frame(&mut self) -> String {
        loop {
            if let Some((frame, rest)) = self.buf.split_once("\n\n") {
                let frame = frame.to_string();
                self.buf = rest.to_string();
                return frame;
            }
            let chunk = self.body.next().await.expect("stream ended").expect("stream failed");
            self.buf.push_str(std::str::from_utf8(&chunk).unwrap());
        }
    }

    /// The next message. Keep-alives are skipped and do not extend the wait.
    async fn message(&mut self) -> Message {
        tokio::time::timeout(WAIT, self.read_message()).await.expect("no message in time")
    }

    async fn read_message(&mut self) -> Message {
        loop {
            let frame = self.read_frame().await;
            let field = |name: &str| frame.lines().find_map(|l| l.strip_prefix(name)).map(str::to_string);
            let Some(id) = field("id: ") else { continue };
            let data = serde_json::from_str(&field("data: ").expect("data")).expect("data is JSON");
            return Message { id: id.parse().expect("id is a seq"), kind: field("event: ").expect("event"), data };
        }
    }

    async fn ids(&mut self, n: usize) -> Vec<i64> {
        let mut ids = Vec::with_capacity(n);
        for _ in 0..n {
            ids.push(self.message().await.id);
        }
        ids
    }

    /// Nothing more arrives for a moment.
    async fn assert_quiet(&mut self) {
        let more = tokio::time::timeout(Duration::from_millis(200), self.message()).await;
        assert!(more.is_err(), "unexpected message: {more:?}");
    }
}

fn note(body: &str) -> Value {
    json!({"kind": "note", "body": body})
}

async fn create_note(fx: &Fixture, body: &str) {
    let r = send(fx.browser(), Method::POST, &annotations_uri(), &[(LOGIN_HEADER, LOGIN)], Some(note(body))).await;
    assert_eq!(r.status, StatusCode::CREATED);
}

async fn post_focus(fx: &Fixture, body: Value) -> Reply {
    send(fx.agent(), Method::POST, "/api/focus", &[("Authorization", &fx.bearer())], Some(body)).await
}

/// Write an event to the log without telling the bus.
fn append(fx: &Fixture, n: i64) -> Event {
    fx.state.store.append_event(&Author::User("reader".into()), "focus", json!({ "n": n })).unwrap()
}

fn log(fx: &Fixture) -> Vec<Event> {
    fx.state.store.events_since(0, 100_000).unwrap()
}

#[tokio::test]
async fn resume_from_last_event_id() {
    let fx = Fixture::new();
    for body in ["one", "two", "three"] {
        create_note(&fx, body).await;
    }
    let mut client = Client::browser(&fx, Some(1)).await;
    create_note(&fx, "four").await;
    let stored = log(&fx);
    for seq in [2, 3, 4] {
        let m = client.message().await;
        assert_eq!(m.id, seq);
        assert_eq!(m.kind, "annotation.created");
        assert_eq!(m.data, serde_json::to_value(&stored[seq as usize - 1]).unwrap());
    }
    client.assert_quiet().await;
}

#[tokio::test]
async fn two_streams_both_receive() {
    let fx = Fixture::new();
    let mut browser = Client::browser(&fx, None).await;
    let mut agent = Client::connect(fx.agent(), ("Authorization", &fx.bearer()), None).await;
    create_note(&fx, "hello").await;
    for client in [&mut browser, &mut agent] {
        let m = client.message().await;
        assert_eq!((m.id, m.kind.as_str()), (1, "annotation.created"));
        assert_eq!(m.data["author"], "reader");
    }
}

#[tokio::test]
async fn focus_is_broadcast() {
    let fx = Fixture::new();
    let mut client = Client::browser(&fx, None).await;
    let region = json!({"image": SHA, "shape": {"type": "rect", "x": 0.1, "y": 0.2, "w": 0.3, "h": 0.4}});
    let r = post_focus(&fx, json!({"manuscript": MS, "page": PAGE, "region": region, "author": "reader"})).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let event = r.json();
    assert_eq!(event["seq"], 1);
    assert_eq!(event["kind"], "focus");
    assert_eq!(event["author"], "agent:scribe");
    assert_eq!(event["payload"], json!({"manuscript": MS, "page": PAGE, "region": region}));

    let m = client.message().await;
    assert_eq!((m.id, m.kind.as_str()), (1, "focus"));
    assert_eq!(m.data, event);
    assert_eq!(serde_json::to_value(log(&fx)).unwrap(), json!([event]));
}

#[tokio::test]
async fn without_last_event_id_only_new_events_are_sent() {
    let fx = Fixture::new();
    create_note(&fx, "before").await;
    let mut client = Client::browser(&fx, None).await;
    create_note(&fx, "after").await;
    assert_eq!(client.ids(1).await, [2]);
    client.assert_quiet().await;
}

#[tokio::test]
async fn last_event_id_ahead_of_the_log_still_gets_new_events() {
    let fx = Fixture::new();
    create_note(&fx, "one").await;
    let mut client = Client::browser(&fx, Some(40)).await;
    create_note(&fx, "two").await;
    assert_eq!(client.ids(1).await, [2]);
}

#[tokio::test]
async fn replay_spans_several_store_pages() {
    let fx = Fixture::new();
    for n in 1..=1100 {
        append(&fx, n);
    }
    let mut client = Client::browser(&fx, Some(0)).await;
    assert_eq!(client.ids(1100).await, (1..=1100).collect::<Vec<_>>());
    client.assert_quiet().await;
}

/// The fixture's bus holds 16 events and the stream is only read when the
/// client reads, so 50 events overflow it: the rest must come from the log.
#[tokio::test]
async fn lagging_stream_recovers_from_the_log() {
    let fx = Fixture::new();
    let mut client = Client::browser(&fx, None).await;
    for n in 1..=50 {
        fx.state.bus.send(append(&fx, n)).unwrap();
    }
    assert_eq!(client.ids(50).await, (1..=50).collect::<Vec<_>>());
    create_note(&fx, "live again").await;
    assert_eq!(client.ids(1).await, [51]);
    client.assert_quiet().await;
}

/// Two writers can commit in one order and reach the bus in the other.
#[tokio::test]
async fn events_reaching_the_bus_out_of_order_are_sent_in_order() {
    let fx = Fixture::new();
    let mut client = Client::browser(&fx, None).await;
    let (first, second, third) = (append(&fx, 1), append(&fx, 2), append(&fx, 3));
    for event in [second, third, first] {
        fx.state.bus.send(event).unwrap();
    }
    assert_eq!(client.ids(3).await, [1, 2, 3]);
    client.assert_quiet().await;
}

/// Another process (an import run from the command line) appends to the
/// same database file; nothing puts its events on this server's bus.
#[tokio::test]
async fn events_written_by_another_process_arrive_within_3_seconds() {
    let fx = Fixture::new();
    let watcher = tokio::spawn(ws_api::watch_log(fx.state.clone()));
    create_note(&fx, "ours").await;
    let mut live = Client::browser(&fx, None).await;
    let mut resumed = Client::browser(&fx, Some(0)).await;
    assert_eq!(resumed.ids(1).await, [1]);

    let other = ws_store::Store::open(&fx.state.cfg.data_dir.join("workshop.db")).unwrap();
    for n in 1..=3 {
        other.append_event(&Author::Agent("importer".into()), "manuscript.imported", json!({ "n": n })).unwrap();
    }
    for client in [&mut live, &mut resumed] {
        let ids = tokio::time::timeout(Duration::from_secs(3), client.ids(3)).await;
        assert_eq!(ids.expect("not within 3 s"), [2, 3, 4]);
    }
    create_note(&fx, "ours again").await;
    assert_eq!(live.ids(1).await, [5]);
    live.assert_quiet().await;
    watcher.abort();
}

#[tokio::test]
async fn bad_last_event_id_is_refused() {
    let fx = Fixture::new();
    for bad in ["abc", "-1", "1.5", "", "99999999999999999999"] {
        let r = get(fx.browser(), "/api/stream", &[(LOGIN_HEADER, LOGIN), ("Last-Event-ID", bad)]).await;
        assert_error(&r, StatusCode::BAD_REQUEST, "Last-Event-ID must be a non-negative integer");
    }
    let twice = [(LOGIN_HEADER, LOGIN), ("Last-Event-ID", "1"), ("Last-Event-ID", "2")];
    let r = get(fx.browser(), "/api/stream", &twice).await;
    assert_error(&r, StatusCode::BAD_REQUEST, "Last-Event-ID must be a non-negative integer");
}

#[tokio::test]
async fn stream_requires_the_listeners_credential() {
    let fx = Fixture::new();
    assert_unauthorized(&get(fx.browser(), "/api/stream", &[]).await);
    assert_unauthorized(&get(fx.browser(), "/api/stream", &[("Authorization", &fx.bearer())]).await);
    assert_unauthorized(&get(fx.agent(), "/api/stream", &[(LOGIN_HEADER, LOGIN)]).await);
}

#[tokio::test(start_paused = true)]
async fn idle_stream_sends_a_keep_alive_every_15_seconds() {
    let fx = Fixture::new();
    let mut client = Client::browser(&fx, None).await;
    let start = tokio::time::Instant::now();
    for beat in 1..=2 {
        let frame = client.frame().await;
        assert!(frame.starts_with(':'), "not a comment: {frame:?}");
        assert_eq!(start.elapsed(), Duration::from_secs(15 * beat));
    }
}

/// Writers on both listeners keep adding events while a client replays,
/// drops its connection part-way and resumes from the last id it saw.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_writes_during_replay_and_reconnect_lose_and_repeat_nothing() {
    const BACKLOG: i64 = 700;
    const PER_WRITER: usize = 150;
    const FIRST_CONNECTION: usize = 760;
    let fx = std::sync::Arc::new(Fixture::new());
    for n in 1..=BACKLOG {
        append(&fx, n);
    }
    let notes = tokio::spawn({
        let fx = fx.clone();
        async move {
            for i in 0..PER_WRITER {
                create_note(&fx, &format!("note {i}")).await;
            }
        }
    });
    let focuses = tokio::spawn({
        let fx = fx.clone();
        async move {
            for _ in 0..PER_WRITER {
                let r = post_focus(&fx, json!({"manuscript": MS, "page": PAGE})).await;
                assert_eq!(r.status, StatusCode::CREATED);
            }
        }
    });

    let mut first = Client::browser(&fx, Some(0)).await;
    let mut ids = first.ids(FIRST_CONNECTION).await;
    drop(first);
    let total = BACKLOG as usize + 2 * PER_WRITER;
    let mut second = Client::connect(fx.agent(), ("Authorization", &fx.bearer()), ids.last().copied()).await;
    ids.extend(second.ids(total - FIRST_CONNECTION).await);

    notes.await.unwrap();
    focuses.await.unwrap();
    assert_eq!(ids, (1..=total as i64).collect::<Vec<_>>());
    assert_eq!(log(&fx).len(), total);
    second.assert_quiet().await;
}
