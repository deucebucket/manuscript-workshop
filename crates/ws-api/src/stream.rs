//! `GET /api/stream`: the event log as server-sent events.
//!
//! Each message is one [`Event`]: `id` is its `seq`, `event` its kind and
//! `data` the event as JSON. A client that reconnects sends the last `id`
//! it saw as `Last-Event-ID` and gets everything after it, then live
//! events. Without the header the stream starts with the next event
//! written.
//!
//! # Exactly once, in order
//!
//! The log's `seq` is gapless, so a stream that has sent event `n` sends
//! `n + 1` next and nothing else. The bus is only a hint that `n + 1` may
//! exist; the log is the source:
//!
//! - Every stream, resumed or not, subscribes to the bus and only then
//!   reads the log from its starting point. An event written around that
//!   time is in a log page, on the bus, or both.
//! - An event from the bus at or below the last one sent is dropped: the
//!   replay already sent it.
//! - An event from the bus that is not `n + 1` means something was missed
//!   (two writers can commit in one order and reach the bus in the other),
//!   and so does the bus reporting that this receiver lagged. Either way
//!   the stream goes back to reading the log from `n`.
//!
//! Events another process writes to the same database (an import run from
//! the command line) never reach the bus by themselves. [`watch_log`], one
//! task per server, looks at the log every [`LOG_POLL`] and puts the newest
//! event on the bus if the bus has not carried it; each stream then fetches
//! what it is missing by the rule above.
//!
//! If the log cannot be read the stream ends; the client reconnects with
//! its `Last-Event-ID` and loses nothing.
use crate::auth::single;
use crate::error::{blocking, ApiError, ApiResult};
use crate::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::stream::{self, Stream};
use std::collections::VecDeque;
use std::time::Duration;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::broadcast::{Receiver, Sender};
use tokio::time::MissedTickBehavior;
use ws_core::Event;
use ws_store::Store;

/// Header a reconnecting client sends: the `id` of the last message it got.
pub const LAST_EVENT_ID: &str = "last-event-id";

/// An idle stream sends a comment this often, so proxies keep it open and
/// a dead connection is noticed.
pub const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// How often [`watch_log`] looks for events another process wrote.
pub const LOG_POLL: Duration = Duration::from_secs(2);

/// Events read from the log per query while replaying.
const REPLAY_PAGE: u32 = 500;

/// One client's position in the log.
struct Feed {
    store: Store,
    live: Receiver<Event>,
    /// `seq` of the last event handed out; the next one is `last + 1`.
    last: i64,
    /// Read from the log, not yet handed out.
    page: VecDeque<Event>,
    /// Read the log before listening to the bus again.
    replaying: bool,
}

impl Feed {
    /// Start after `resume`, or after the newest event if the client names
    /// none. `between` runs between the two steps; only tests pass one.
    ///
    /// Where to start is settled first, then the bus is subscribed to, and
    /// the first thing the feed does is read the log: an event written
    /// between the two steps is after the start, so the client is owed it,
    /// and that read is what finds it.
    async fn open(store: Store, bus: &Sender<Event>, resume: Option<i64>, between: impl FnOnce()) -> ApiResult<Feed> {
        let reader = store.clone();
        let newest = blocking(move || reader.last_event_seq()).await?;
        // An id ahead of the log (a client that last talked to another
        // database) would otherwise wait for a `seq` that far.
        let last = resume.map_or(newest, |id| id.min(newest));
        between();
        let live = bus.subscribe();
        Ok(Feed { store, live, last, page: VecDeque::new(), replaying: true })
    }

    /// The next event in `seq` order, or `None` when the stream is over.
    async fn next(mut self) -> Option<(Event, Feed)> {
        loop {
            if let Some(event) = self.page.pop_front() {
                self.last = event.seq;
                return Some((event, self));
            }
            if self.replaying {
                let (store, last) = (self.store.clone(), self.last);
                match blocking(move || store.events_since(last, REPLAY_PAGE)).await {
                    Ok(page) if page.is_empty() => self.replaying = false,
                    Ok(page) => self.page = page.into(),
                    Err(_) => {
                        tracing::warn!(last = self.last, "stream ended: the event log could not be read");
                        return None;
                    }
                }
                continue;
            }
            match self.live.recv().await {
                Ok(event) if event.seq <= self.last => {}
                Ok(event) if event.seq == self.last + 1 => self.page.push_back(event),
                Ok(_) | Err(RecvError::Lagged(_)) => self.replaying = true,
                Err(RecvError::Closed) => return None,
            }
        }
    }
}

/// The `Last-Event-ID` header as a `seq`, if the client sent one.
fn last_event_id(headers: &HeaderMap) -> ApiResult<Option<i64>> {
    if !headers.contains_key(LAST_EVENT_ID) {
        return Ok(None);
    }
    single(headers, LAST_EVENT_ID)
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|seq| *seq >= 0)
        .map(Some)
        .ok_or_else(|| ApiError::BadRequest("Last-Event-ID must be a non-negative integer".to_string()))
}

fn message(event: &Event) -> Result<SseEvent, axum::Error> {
    let message = SseEvent::default().id(event.seq.to_string());
    // A line break cannot go in an SSE field. No kind has one; if one ever
    // does, the message goes out unnamed rather than not at all.
    let message = if event.kind.contains(['\r', '\n']) { message } else { message.event(&event.kind) };
    message.json_data(event)
}

pub(crate) async fn stream(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Sse<impl Stream<Item = Result<SseEvent, axum::Error>>>> {
    let resume = last_event_id(&headers)?;
    let feed = Feed::open(state.store, &state.bus, resume, || ()).await?;
    let messages = stream::unfold(feed, |feed| async {
        let (event, feed) = feed.next().await?;
        Some((message(&event), feed))
    });
    Ok(Sse::new(messages).keep_alive(KeepAlive::new().interval(KEEP_ALIVE)))
}

/// Tell the bus about events this server did not write. Runs for as long
/// as it is polled; [`crate::serve_on`] runs one.
pub async fn watch_log(state: AppState) {
    let mut heard = state.bus.subscribe();
    // The highest `seq` the bus is known to have carried.
    let mut announced = 0;
    let mut tick = tokio::time::interval(LOG_POLL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        loop {
            match heard.try_recv() {
                Ok(event) => announced = announced.max(event.seq),
                Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
        let store = state.store.clone();
        let newest = blocking(move || Ok(store.events_since(store.last_event_seq()? - 1, 1)?.pop())).await;
        match newest {
            // One event is enough: a stream that is further behind sees the gap.
            Ok(Some(event)) if event.seq > announced => {
                announced = event.seq;
                let _ = state.bus.send(event);
                // The log moved: another process may have added or removed a manuscript.
                let (store, bus, library) = (state.store.clone(), state.bus.clone(), state.importer.library.clone());
                let _ = tokio::task::spawn_blocking(move || library.check(&store, &bus)).await;
            }
            Ok(_) => {}
            Err(_) => tracing::warn!("the event log could not be read; trying again in {LOG_POLL:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use ws_core::Author;

    /// An event written after the stream chose where to start, but before
    /// it was listening to the bus, is on neither side unless the log is
    /// read once more after subscribing.
    #[tokio::test]
    async fn event_written_while_the_stream_opens_is_delivered() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("workshop.db")).unwrap();
        let author = Author::User("reader".into());
        store.append_event(&author, "focus", json!({})).unwrap();
        let (bus, _keep) = tokio::sync::broadcast::channel(16);

        let write = || {
            let _ = bus.send(store.append_event(&author, "focus", json!({})).unwrap());
        };
        let feed = Feed::open(store.clone(), &bus, None, write).await.unwrap();
        let next = tokio::time::timeout(Duration::from_secs(5), feed.next()).await;
        let (event, feed) = next.expect("the event was not delivered").expect("stream ended");
        assert_eq!(event.seq, 2);

        // And only once, whether it came from the log, the bus or both.
        let _ = bus.send(store.append_event(&author, "focus", json!({})).unwrap());
        let (event, _) = feed.next().await.unwrap();
        assert_eq!(event.seq, 3);
    }
}
