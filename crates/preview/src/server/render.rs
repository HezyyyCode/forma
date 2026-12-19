//! A single worker owns the session. Socket tasks never lock it or run user code.

use super::routes::{Operation, Reply, dispatch};
use crate::{PreviewApp, PreviewSession};
use std::io;
use tokio::{
    sync::{mpsc, oneshot},
    task::{self, JoinHandle},
};

struct Job {
    request: Operation,
    reply: oneshot::Sender<Reply>,
}

pub(super) struct Renderer {
    queue: mpsc::Sender<Job>,
}

impl Renderer {
    pub(super) fn start<A>(mut session: PreviewSession<A>) -> (Self, JoinHandle<()>)
    where
        A: PreviewApp + Send,
        A::Action: Send + Sync,
    {
        let (queue, mut requests) = mpsc::channel::<Job>(8);
        let worker = task::spawn_blocking(move || {
            while let Some(Job { request, reply }) = requests.blocking_recv() {
                if !reply.is_closed() {
                    let _ = reply.send(dispatch(&request, &mut session));
                }
            }
        });
        (Self { queue }, worker)
    }

    pub(super) async fn render(&self, request: Operation) -> io::Result<Reply> {
        let (reply, response) = oneshot::channel();
        self.queue
            .send(Job { request, reply })
            .await
            .map_err(|_| io::Error::other("preview worker stopped"))?;
        response.await.map_err(io::Error::other)
    }

    pub(super) async fn closed(&self) {
        self.queue.closed().await;
    }
}
