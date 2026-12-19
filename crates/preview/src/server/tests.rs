//! Exercise the same HTTP handling path as TCP clients without requiring a listener.

use super::*;
use crate::Workbench;
use forma_model::{DENSITY, Node, Profile};
use serde_json::json;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn test_page() -> LivePage {
    LivePage::new(b"\0asm".to_vec(), "")
}

async fn exchange(
    session: &Server,
    request: &str,
) -> Result<(String, Vec<u8>), Box<dyn std::error::Error>> {
    // Small buffers force both endpoints to handle partial reads and writes.
    let (mut client, server) = tokio::io::duplex(127);
    let mut bytes = Vec::new();
    let roundtrip = async {
        client.write_all(request.as_bytes()).await?;
        client.shutdown().await?;
        client.read_to_end(&mut bytes).await?;
        io::Result::Ok(())
    };
    tokio::try_join!(roundtrip, http::respond(server, session, 42))?;
    let end = bytes
        .windows(4)
        .position(|chunk| chunk == b"\r\n\r\n")
        .ok_or("missing HTTP header boundary")?;
    let body = bytes.split_off(end + 4);
    Ok((String::from_utf8(bytes)?, body))
}

async fn send_input(
    session: &Server,
    event: &serde_json::Value,
) -> Result<(String, Vec<u8>), Box<dyn std::error::Error>> {
    let body = event.to_string();
    let request = format!(
        "POST /api/input HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    exchange(session, &request).await
}

#[tokio::test]
async fn workbench_routes_share_rendered_state_and_encode_world_pixels() {
    let app =
        Workbench::new("Preview").world_panel("board", "Board", Profile::new(120, 80), || {
            Node::stack("board").child(Node::new("tile").at(20, 30).size(60, 24).bg_rgb(0x203040))
        });
    let session = app.into_session().unwrap();
    let local_info = session.describe::<String>();
    let (session, _worker) = Server::start(session, test_page());
    let request = async |method: &str, target: &str| {
        let raw =
            format!("{method} {target} HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n");
        exchange(&session, &raw).await.unwrap()
    };
    let (headers, html) = request("GET", "/").await;
    assert!(headers.starts_with("HTTP/1.1 200 OK"));
    assert_eq!(html, session.page.html.as_bytes());
    assert!(headers.contains("Cache-Control: no-store"));
    let (headers, module) = request("GET", &session.page.module_path).await;
    assert_eq!(module, session.page.module);
    assert!(headers.contains("Cache-Control: private, max-age=31536000, immutable"));
    for (method, path) in [
        ("GET", "/workbench-stale.wasm"),
        ("POST", session.page.module_path.as_str()),
    ] {
        let (headers, _) = request(method, path).await;
        assert!(headers.starts_with("HTTP/1.1 404 Not Found"));
        assert!(headers.contains("Cache-Control: no-store"));
    }
    let (headers, body) = request("GET", "/favicon.ico").await;
    assert!(headers.starts_with("HTTP/1.1 204 No Content"));
    assert!(body.is_empty());
    let (headers, info) = request("GET", "/api/info").await;
    assert!(headers.contains("Cache-Control: no-store"));
    let remote_info: crate::session::SessionInfo<String> = serde_json::from_slice(&info).unwrap();
    assert_eq!(remote_info.title, "Preview");
    assert_eq!(remote_info.title, local_info.title);
    assert_eq!(remote_info.entries, local_info.entries);
    let (_, scene) = request("POST", "/api/render").await;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&scene).unwrap()["presentation"],
        "WorldPanel"
    );
    let (headers, pixels) = request("GET", "/api/pixels?x=0&y=0&w=120&h=80").await;
    assert!(headers.starts_with("HTTP/1.1 200 OK"));
    assert!(headers.contains("Cache-Control: no-store"));
    assert_eq!(pixels.len(), 120 * 80 * usize::from(DENSITY).pow(2) * 4);
    assert!(pixels.as_chunks::<4>().0.iter().any(|rgba| rgba[3] != 0));
    assert!(headers.contains(&format!("Content-Length: {}\r\n", pixels.len())));
    let (_, escaped) = request("GET", "/api/pixels?x=0&y=0&%77=12%30&h=80&w=1").await;
    assert_eq!(escaped, pixels);
    let (headers, body) = request("GET", "/api/events").await;
    assert!(headers.contains("text/event-stream"));
    assert_eq!(body, b"event: boot\ndata: 42\n\n");
}

#[tokio::test]
async fn pointer_routes_require_an_explicit_shift_state_before_dispatch()
-> Result<(), Box<dyn std::error::Error>> {
    let app = Workbench::new("Preview").screen(
        "canvas",
        "Canvas",
        || {
            Node::new("target")
                .size(40, 40)
                .on_click(())
                .on_secondary(())
        },
        |_, ()| Ok(()),
    );
    let (session, _worker) = Server::start(app.into_session().unwrap(), test_page());
    for kind in ["press", "secondary"] {
        let (_, frame) = exchange(&session, "POST /api/render HTTP/1.1\r\n\r\n").await?;
        let state: serde_json::Value = serde_json::from_slice(&frame).unwrap();
        let mut event = json!({"kind":kind,"generation": state["generation"], "point":[5,5]});
        if kind == "press" {
            event["index"] = state["frame"]["semantics"][0]["target"]["index"].clone();
        }
        let (headers, _) = send_input(&session, &event).await?;
        assert!(headers.starts_with("HTTP/1.1 400 Bad Request"), "{headers}");
        event["shift"] = json!(kind == "secondary");
        let mut malformed = event.clone();
        malformed["unexpected"] = json!(true);
        assert!(
            send_input(&session, &malformed)
                .await?
                .0
                .starts_with("HTTP/1.1 400 Bad Request")
        );
        let (headers, body) = send_input(&session, &event).await?;
        assert!(headers.starts_with("HTTP/1.1 200 OK"), "{headers}");
        if kind == "secondary" {
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                true
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn navigation_returns_the_new_focus_in_one_response() -> Result<(), Box<dyn std::error::Error>>
{
    let app = Workbench::new("Preview").screen(
        "canvas",
        "Canvas",
        || {
            Node::column("page")
                .child(Node::new("top").size(40, 20).on_click(()))
                .child(Node::new("bottom").size(40, 20).on_click(()))
        },
        |_, ()| Ok(()),
    );
    let (session, _worker) = Server::start(app.into_session().unwrap(), test_page());
    let (_, frame) = exchange(&session, "POST /api/render HTTP/1.1\r\n\r\n").await?;
    let state: serde_json::Value = serde_json::from_slice(&frame).unwrap();
    let generation = &state["generation"];
    assert_eq!(state["focused"], 0);
    for event in [
        json!({"kind":"shortcut", "generation":generation, "focus":0, "key":2}),
        json!({"kind":"navigate", "generation":generation, "focus":1, "key":2}),
    ] {
        let (headers, _) = send_input(&session, &event).await?;
        assert!(headers.starts_with("HTTP/1.1 400 Bad Request"), "{headers}");
    }
    let down = json!({"kind":"navigate", "generation":generation, "key":"Down"});
    let (headers, body) = send_input(&session, &down).await?;
    assert!(headers.starts_with("HTTP/1.1 200 OK"), "{headers}");
    let moved: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(moved["focused"], 1);
    let again = json!({"kind":"navigate", "generation":moved["generation"], "key":"Down"});
    assert_eq!(send_input(&session, &again).await?.1, b"null");
    Ok(())
}

#[tokio::test]
async fn invalid_requests_finish_with_a_response_before_another_render() {
    let app = Workbench::new("Preview").world_panel("card", "Card", Profile::new(60, 30), || {
        Node::text("title", "Ready")
    });
    let (session, _worker) = Server::start(app.into_session().unwrap(), test_page());
    for (raw, status) in [
        (
            "POST /api/input HTTP/1.1\r\nContent-Length: 8\r\n\r\n{}",
            "400 Bad Request",
        ),
        ("GET /missing HTTP/1.1\r\n\r\n", "404 Not Found"),
        ("POST /api/render HTTP/1.1\r\n\r\n", "200 OK"),
    ] {
        let (headers, body) = exchange(&session, raw).await.unwrap();
        assert!(
            headers.starts_with(&format!("HTTP/1.1 {status}")),
            "{headers}"
        );
        assert!(serde_json::from_slice::<serde_json::Value>(&body).is_ok());
    }
}

#[tokio::test]
async fn stalled_image_writes_leave_input_responsive_and_release_the_worker() {
    use tokio::time::{Duration, timeout};
    let app =
        Workbench::new("Busy").hud("canvas", "Canvas", Default::default(), || Node::new("root"));
    let (renderer, worker) = Server::start(app.into_session().unwrap(), test_page());
    exchange(&renderer, "POST /api/render HTTP/1.1\r\n\r\n")
        .await
        .unwrap();
    let mut pending = JoinSet::new();
    let mut sockets = Vec::new();
    for _ in 0..2 {
        let (mut client, server) = tokio::io::duplex(128);
        let sender = Arc::clone(&renderer);
        pending.spawn(async move { http::respond(server, &sender, 42).await });
        client
            .write_all(b"GET /api/pixels?x=0&y=0&w=40&h=40 HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut status = [0; 15];
        client.read_exact(&mut status).await.unwrap();
        assert_eq!(&status, b"HTTP/1.1 200 OK");
        sockets.push(client);
    }
    assert_eq!(renderer.images.available_permits(), 0);
    let (_, body) = timeout(
        Duration::from_secs(2),
        exchange(&renderer, "GET /api/info HTTP/1.1\r\n\r\n"),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["title"],
        "Busy"
    );
    // Disconnect both readers while the writes are still waiting for capacity.
    drop(sockets);
    while let Some(result) = timeout(Duration::from_secs(2), pending.join_next())
        .await
        .unwrap()
    {
        assert_eq!(
            result.unwrap().unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
    }
    assert_eq!(renderer.images.available_permits(), 2);
    drop(renderer);
    timeout(Duration::from_secs(2), worker)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn slow_transfers_have_separate_limits_and_return_capacity_on_disconnect() {
    use tokio::time::{Duration, timeout};
    let app =
        Workbench::new("Busy").hud("canvas", "Canvas", Default::default(), || Node::new("root"));
    let (server, worker) = Server::start(app.into_session().unwrap(), test_page());
    let mut open = JoinSet::new();
    let mut sockets = Vec::new();
    let events = "GET /api/events HTTP/1.1\r\n\r\n";
    let pixels = "GET /api/pixels?x=0&y=0&w=40&h=40 HTTP/1.1\r\n\r\n";
    let render = "POST /api/render HTTP/1.1\r\n\r\n";
    exchange(&server, render).await.unwrap();
    timeout(Duration::from_secs(3), async {
        for (path, limit, permits) in [
            (events, MAX_EVENT_STREAMS, &server.events),
            (pixels, MAX_IMAGE_REQUESTS, &server.image_requests),
        ] {
            for _ in 0..limit {
                let (mut client, stream) = tokio::io::duplex(256);
                let shared = Arc::clone(&server);
                open.spawn(async move { http::respond(stream, &shared, 7).await });
                client.write_all(path.as_bytes()).await.unwrap();
                sockets.push(client);
            }
            while permits.available_permits() != 0 {
                tokio::task::yield_now().await;
            }
            let (status, body) = exchange(&server, path).await.unwrap();
            assert!(status.starts_with("HTTP/1.1 503 Service Unavailable"));
            assert!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"].is_string()
            );
        }
        // Requests enter the session queue before the captured frames acquire slots.
        while server.images.available_permits() != 0 {
            tokio::task::yield_now().await;
        }
        for path in [render, "GET / HTTP/1.1\r\n\r\n"] {
            let (status, _) = exchange(&server, path).await.unwrap();
            assert!(status.starts_with("HTTP/1.1 200 OK"));
        }
        drop(sockets);
        while let Some(result) = open.join_next().await {
            if let Err(error) = result.unwrap() {
                assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
            }
        }
        assert_eq!(server.events.available_permits(), MAX_EVENT_STREAMS);
        assert_eq!(
            server.image_requests.available_permits(),
            MAX_IMAGE_REQUESTS
        );
        assert_eq!(server.images.available_permits(), 2);
        for path in [events, pixels] {
            let (status, _) = exchange(&server, path).await.unwrap();
            assert!(status.starts_with("HTTP/1.1 200 OK"));
        }
        drop(server);
        worker.await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn streamed_bands_keep_the_requested_frame_while_the_session_changes()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = Workbench::new("Bands")
        .hud("first", "First", Default::default(), || {
            Node::stack("root").children([
                Node::new("stripe")
                    .at(41, 12)
                    .size(99, 213)
                    .bg_rgb(0x5882ce),
                Node::new("tail").at(153, 180).size(32, 27).bg_rgb(0x951337),
            ])
        })
        .hud("second", "Second", Default::default(), || {
            Node::new("empty")
        })
        .into_session()?;
    session.render()?;
    // Include a clipped first row and a short final band.
    let expected = session.pixels(13, 21, 411, 205)?;
    assert!(expected.len() > 2 * 1024 * 1024);
    assert!(expected.iter().any(|&b| b != 0));
    let (server, worker) = Server::start(session, test_page());
    let (mut client, socket) = tokio::io::duplex(8192);
    let shared = Arc::clone(&server);
    let sending = tokio::spawn(async move { http::respond(socket, &shared, 42).await });
    client
        .write_all(b"GET /api/pixels?x=13&y=21&w=411&h=205 HTTP/1.1\r\n\r\n")
        .await?;
    let mut prefix = [0; 15];
    client.read_exact(&mut prefix).await?;
    assert_eq!(&prefix, b"HTTP/1.1 200 OK");
    let (headers, _) = send_input(&server, &json!({"kind":"open","index":1})).await?;
    assert!(headers.starts_with("HTTP/1.1 200 OK"));
    let (headers, _) = exchange(&server, "POST /api/render HTTP/1.1\r\n\r\n").await?;
    assert!(headers.starts_with("HTTP/1.1 200 OK"));
    let mut bytes = Vec::new();
    client.read_to_end(&mut bytes).await?;
    sending.await??;
    let split = bytes
        .windows(4)
        .position(|chunk| chunk == b"\r\n\r\n")
        .ok_or("missing header")?;
    assert!(
        std::str::from_utf8(&bytes[..split])?
            .contains(&format!("Content-Length: {}", expected.len()))
    );
    let body = &bytes[split + 4..];
    assert_eq!(body.len(), expected.len());
    assert!(body == expected);
    let (_, next) = exchange(
        &server,
        "GET /api/pixels?x=41&y=21&w=10&h=10 HTTP/1.1\r\n\r\n",
    )
    .await?;
    assert!(next.iter().all(|&byte| byte == 0));
    assert_eq!(server.images.available_permits(), 2);
    drop(server);
    worker.await?;
    Ok(())
}

#[tokio::test]
async fn cancelling_a_partial_pixel_transfer_releases_its_buffer_and_request_slot()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = Workbench::new("Cancel")
        .hud("canvas", "Canvas", Default::default(), || {
            Node::new("page").bg_rgb(0xabc123)
        })
        .into_session()?;
    session.render()?;
    let (server, worker) = Server::start(session, test_page());
    let (mut client, socket) = tokio::io::duplex(256);
    let shared = Arc::clone(&server);
    let task = tokio::spawn(async move { http::respond(socket, &shared, 42).await });
    client
        .write_all(b"GET /api/pixels?x=0&y=0&w=960&h=540 HTTP/1.1\r\n\r\n")
        .await?;
    // The first band cannot fit in the socket. Abort during its write.
    let mut prefix = [0; 256];
    client.read_exact(&mut prefix).await?;
    assert!(prefix.starts_with(b"HTTP/1.1 200 OK"));
    assert_eq!(server.images.available_permits(), 1);
    assert_eq!(
        server.image_requests.available_permits(),
        MAX_IMAGE_REQUESTS - 1
    );
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert_eq!(server.images.available_permits(), 2);
    assert_eq!(
        server.image_requests.available_permits(),
        MAX_IMAGE_REQUESTS
    );
    let (status, _) = exchange(&server, "GET /api/info HTTP/1.1\r\n\r\n").await?;
    assert!(status.starts_with("HTTP/1.1 200 OK"));
    drop(server);
    worker.await?;
    Ok(())
}

#[tokio::test]
async fn hud_pixels_respect_requested_viewport_without_changing_the_session()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = Workbench::new("Viewport")
        .hud("shade", "Shade", Default::default(), || {
            Node::new("shade")
                .size(960, 540)
                .draw(|p| p.backdrop(forma_model::Rgba::rgba(0x123456, 112)))
        })
        .into_session()?;
    session.render()?;
    let (server, _worker) = Server::start(session, test_page());
    for (suffix, status) in [
        ("&viewport=4%3A3", 200),
        ("", 400),
        ("&viewport=invalid", 400),
        ("&viewport=16:10", 200),
    ] {
        let request = format!("GET /api/pixels?x=959&y=599&w=1&h=1{suffix} HTTP/1.1\r\n\r\n");
        let (headers, pixels) = exchange(&server, &request).await?;
        assert!(
            headers.starts_with(&format!("HTTP/1.1 {status}")),
            "{headers}"
        );
        if status == 200 {
            assert_eq!(
                pixels,
                [18, 52, 86, 112].repeat(usize::from(DENSITY).pow(2))
            );
        }
    }
    Ok(())
}
