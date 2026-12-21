//! Local preview listener and connection lifecycle.

mod http;
mod pixels;
mod render;
mod routes;
#[cfg(all(test, feature = "build"))]
mod tests;

use crate::{PreviewApp, PreviewError, PreviewSession, web::LivePage};
use render::Renderer;
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, oneshot},
    task::JoinSet,
};

const MAX_CONNECTIONS: usize = 32;
// Leave room for short requests even when event streams or image readers stall.
const MAX_EVENT_STREAMS: usize = MAX_CONNECTIONS / 2;
const MAX_IMAGE_REQUESTS: usize = MAX_CONNECTIONS / 4;

struct Server {
    renderer: Renderer,
    events: Semaphore,
    image_requests: Semaphore,
    images: Arc<Semaphore>,
    page: LivePage,
}

impl Server {
    fn start<A>(
        session: PreviewSession<A>,
        page: LivePage,
    ) -> (Arc<Self>, tokio::task::JoinHandle<()>)
    where
        A: PreviewApp + Send,
        A::Local: Send,
        A::Shared: Send,
        A::Action: Send + Sync,
    {
        let (renderer, worker) = Renderer::start(session);
        let server = Self {
            renderer,
            events: Semaphore::new(MAX_EVENT_STREAMS),
            image_requests: Semaphore::new(MAX_IMAGE_REQUESTS),
            images: Arc::new(Semaphore::new(2)),
            page,
        };
        (Arc::new(server), worker)
    }
}

/// Local IPv4 listener settings for the preview workbench.
#[derive(Debug, Clone, Copy)]
pub struct ServerConfig {
    /// Port to bind. Use zero to let the operating system select a port.
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { port: 4173 }
    }
}

/// Background preview server. Dropping the handle stops all connections and rendering.
pub struct RunningServer {
    addr: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    handle: Option<JoinHandle<io::Result<()>>>,
}

impl RunningServer {
    /// Return the address selected when the listener started.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stop accepting connections, cancel pending I/O and finish the current render.
    pub fn shutdown(self) {
        drop(self);
    }

    fn join(&mut self) -> io::Result<()> {
        if let Some(handle) = self.handle.take() {
            handle
                .join()
                .map_err(|_| io::Error::other("preview thread panicked"))??;
        }
        Ok(())
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = self.join();
    }
}

/// Serve the preview session until the listener stops.
///
/// # Errors
///
/// Returns an I/O error if the listener or rendering worker fails.
pub fn serve<A>(session: PreviewSession<A>, config: ServerConfig) -> Result<(), PreviewError>
where
    A: PreviewApp + Send,
    A::Local: Send,
    A::Shared: Send,
    A::Action: Send + Sync,
{
    let mut server = spawn(session, config)?;
    println!("Forma Preview listening on http://{}", server.addr());
    server.join()?;
    Ok(())
}

/// Run the preview listener on a background thread.
///
/// # Errors
///
/// Returns an I/O error if the listener or its runtime cannot start.
pub fn spawn<A>(
    session: PreviewSession<A>,
    config: ServerConfig,
) -> Result<RunningServer, PreviewError>
where
    A: PreviewApp + Send,
    A::Local: Send,
    A::Shared: Send,
    A::Action: Send + Sync,
{
    let page = crate::web::live_page()?;
    let socket = std::net::TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, config.port))?;
    let addr = socket.local_addr()?;
    socket.set_nonblocking(true)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;
    let listener = {
        let _guard = runtime.enter();
        TcpListener::from_std(socket)?
    };
    let (stop, shutdown) = oneshot::channel();
    let handle = thread::Builder::new()
        .name("forma-preview".into())
        .spawn(move || {
            runtime.block_on(async move {
                let (server, worker) = Server::start(session, page);
                let result = accept_loop(listener, server, shutdown).await;
                worker.await.map_err(io::Error::other)?;
                result
            })
        })?;
    Ok(RunningServer {
        addr,
        stop: Some(stop),
        handle: Some(handle),
    })
}

async fn accept_loop(
    listener: TcpListener,
    server: Arc<Server>,
    mut stop: oneshot::Receiver<()>,
) -> io::Result<()> {
    let boot_id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    let mut connections = JoinSet::new();
    let result = loop {
        tokio::select! {
            _ = &mut stop => break Ok(()),
            _ = server.renderer.closed() => break Err(io::Error::other("preview worker stopped")),
            _ = connections.join_next(), if !connections.is_empty() => {}
            incoming = listener.accept(), if connections.len() < MAX_CONNECTIONS => {
                let (stream, _) = match incoming {
                    Ok(connection) => connection,
                    Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => continue,
                    Err(error) => break Err(error),
                };
                let server = Arc::clone(&server);
                connections.spawn(async move {
                    // A client may disconnect at any point, including during a frame write.
                    let _ = http::respond(stream, &server, boot_id).await;
                });
            }
        }
    };
    connections.shutdown().await;
    result
}
