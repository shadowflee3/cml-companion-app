//! One long request to CML.tools that carries reading after reading, one line each. A request for each reading would cost
//! the site about ten times as much.

use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{ready, Context, Poll};

use bytes::Bytes;
use http_body::Frame;
use reqwest::StatusCode;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{timeout_at, Duration, Instant};

use crate::site::{Site, SiteError};

/// So many readings may wait to be sent. When the way is full, readings are left out, because late ones are of no use.
const MOST_WAITING: usize = 4;
/// How long to wait for the site's answer after the last line.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

pub struct Way {
    /// None once the last line was given.
    lines: Option<mpsc::Sender<Bytes>>,
    answer: JoinHandle<Result<StatusCode, SiteError>>,
    pub opened: Instant,
    closed: Option<Instant>,
}

impl Way {
    pub fn open(site: Arc<Site>, endpoint: &'static str, ticket: String) -> Self {
        let (lines, waiting) = mpsc::channel(MOST_WAITING);
        let body = reqwest::Body::wrap(LineBody(waiting));
        let answer = tokio::spawn(async move { site.send_lines(endpoint, &ticket, body).await });
        Way { lines: Some(lines), answer, opened: Instant::now(), closed: None }
    }

    /// Room for one line. None when the way is full, or when it is closing.
    pub fn room(&self) -> Option<mpsc::Permit<'_, Bytes>> {
        self.lines.as_ref()?.try_reserve().ok()
    }

    /// No more lines. What waits is still sent, and then the answer comes.
    pub fn close(&mut self) {
        if self.lines.take().is_some() {
            self.closed = Some(Instant::now());
        }
    }

    pub fn is_closing(&self) -> bool {
        self.lines.is_none()
    }

    /// The site's answer, at the end of the request or at the first line that it didn't take. None when there was none.
    pub async fn answer(&mut self) -> Option<StatusCode> {
        let answer = &mut self.answer;
        let done = match self.closed {
            Some(closed) => timeout_at(closed + ANSWER_WITHIN, answer).await.ok()?,
            None => answer.await,
        };
        done.ok()?.ok()
    }
}

impl Drop for Way {
    fn drop(&mut self) {
        self.answer.abort();
    }
}

struct LineBody(mpsc::Receiver<Bytes>);

impl http_body::Body for LineBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        Poll::Ready(ready!(self.0.poll_recv(cx)).map(|line| Ok(Frame::data(line))))
    }
}
