# Preview sessions

[Documentation](README.md) · [Using the workbench](preview.md) · [Rust API](README.md#api-reference)

Use this reference when writing a custom preview, testing player input from Rust or consuming frames outside the browser. For a local development server, start with [Run a preview](preview.md#run-a-preview).

[Session ownership](#session-ownership) · [Players and timing](#player-slots-and-timing) · [Navigation](#navigation-in-the-workbench) · [Input](#route-input) · [Server limits](#native-server-lifetime) · [Pixel buffers](#reuse-a-pixel-buffer) · [Benchmarks](#measure-session-updates)

## Session ownership

Live and offline previews use the same [Leptos components](../crates/preview/src/web/client/workbench.rs). The [canvas](../crates/preview/src/web/client/canvas.rs) places accessible controls over the frame. The [client](../crates/preview/src/web/client/runtime.rs) queues input and ignores stale events.

| Mode | Session | [Document and assets](../crates/preview/src/web/native.rs) |
| --- | --- | --- |
| Live | One native session per server, shared by all tabs | The server renders the page once and serves a separate WebAssembly module with a content hash in its URL. |
| Offline | One session per open page | The HTML file embeds the program, browser player and assets. |

`Workbench::program` runs the same `Program` as Pumpkin. For a custom preview built from owned `Node` trees, start with `Workbench::new` and register entries directly.

| Entry | Registration | Input |
| --- | --- | --- |
| Screen | `screen` | Action handler with `ActionContext` |
| HUD | `hud` for one layer or `hud_stack` for several | Passive |
| Native dialog | `native_dialog` or `interactive_native_dialog` | Passive or primary actions |
| World panel | `world_panel` or `interactive_world_panel` | Passive or panel actions |
| Native form | `native_form` | `Some(FormValues)` on submit, `None` on cancel |

Use `on_reset` to clear state stored outside the program, such as a simulated server’s request log. See [Rust preview tests](../crates/forma/guide/testing.md) for dispatch, timers and pixels.

## Player slots and timing

`Workbench::program("Example", program)?.players(4)` increases the default player count from two to four. Use `PreviewSession::switch_player`, `reconnect` and `disconnect` with zero-based slots. Render after changing players and use the new generation for input. The snapshot reports the simulated Minecraft language in `clientLocale` and the program’s effective language and text direction in `locale` and `direction`.

Background players’ timers still run when the preview clock advances. By default, the preview samples motion at the surface cadence. Use `Workbench::smooth_preview(true)` for a visual target of about 60 frames per second. Each `on_tick` hook keeps its own interval. A late wake calls each due hook once with the time since its previous call. Extra redraws for scrolling, materials or transitions do not advance the simulation early.

For a musical example, implement [`PreviewApp::notes`](../crates/preview/src/app.rs) and start playback from a user action. Return `PreviewNotes` with up to eight MIDI pitches and a new ID for each attack. Keep the ID stable across repaints and return `None` to silence the player. The browser creates its Web Audio context on the first note. The [Demo](../examples/demo/src/preview.rs) schedules the next beat through `PreviewMeta::next_update`.

## Navigation in the workbench

The **Views** selector and `PreviewSession::open(index)` can inspect any registered surface. In a workbench callback, use `ctx.open_page(id)` to open a screen, native dialog or native form. Use `ctx.back()` and `ctx.close_page()` only on a foreground page. A world panel can open a page without joining its history.

For a custom `PreviewApp`, implement `exit_native_dialog` when presenting a live native dialog. The dedicated exit bypasses the action handler. Workbench closes the page and clears history. The Demo preview returns to Home so you can keep exploring.

## Route input

Live clients send JSON to `POST /api/input`. Offline clients call the same [request handler](../crates/preview/src/protocol.rs) in WebAssembly. The `kind` field selects the operation.

- Use the current `generation` for targeted input. A change to `visualRevision` alone leaves the target valid.
- Send `focus` with a target `index` when keyboard focus changes externally. The snapshot's `focused` field identifies the active control.
- Wheel over a list on a screen or world panel to scroll. Hold **Shift** for horizontal motion. `PreviewSession::scroll` takes a generation, a point and a two-axis delta in logical pixels. `PreviewSession::hover` changes canvas hover independently. A wheel event at an end stop leaves hover unchanged. The browser uses `ScrollHint::accepts` to check the top viewport and its ancestors before cancelling page scrolling. The frame performs the final hit test, including controls that block input.
- Send `drag` with the original `generation`, target `index`, `start`, current `end` and `phase`. Start with `Start`, send zero or more `Move` samples and finish with `End` or `Cancel`. Render between phases and keep the original generation for the entire capture.
- Send `navigate` with a value from the target's `keys` list. The session checks control and page bindings, scrolling and focus movement in order. It returns a snapshot or `null` if unhandled.
- Send `submit` with `values` to confirm a form or `cancel` to dismiss it.

The session publishes focus, pointer state and revisions together after encoding succeeds. If rendering fails after a model update, the previous pixels can remain visible. [Input resumes after a successful frame](internals.md#application-and-host-boundaries).

## Native server lifetime

A [session worker](../crates/preview/src/server/render.rs) applies input, runs callbacks and publishes frames in queue order. The asynchronous I/O loop serves the page, module, favicon and event streams directly. It forwards the original input buffer to the worker.

For `/api/pixels`, the worker captures the published drawing streams, resources and visual settings together. Background tasks [draw full-width bands](../crates/preview/src/server/pixels.rs) from this snapshot. A slow reader can keep receiving one frame while the session handles input and publishes the next one.

Each transfer reuses one buffer of up to 1 MiB, or one logical row if a row is wider. The server writes each band before drawing the next. Cancellation lets a running band finish and releases its slot without starting another. An application export runs on the session worker and returns a complete image.

| Limit per server | Behavior at capacity |
| --- | --- |
| 32 active connections | The listener waits for a connection to finish. |
| 16 event streams | Additional streams receive HTTP 503. |
| 8 pixel or export requests combined | Additional image requests receive HTTP 503. Two requests at a time can hold image buffers through the socket write. |
| 8 queued session operations | Socket tasks wait for room in the worker queue. |

On HTTP 503, close unused tabs or wait for outstanding transfers to finish. Request reads and response writes each time out after five seconds. Pixel responses include drawing time. Event streams use a separate heartbeat.

Dropping the handle returned by `spawn` closes connections and waits for the current render to finish.

## Reuse a pixel buffer

When consuming successive snapshots, apply `damage` to the last complete image. Always fetch a full image if the previous one is missing or a snapshot was skipped.

| `damage.kind` | Pixel work |
| --- | --- |
| `none` | Keep the previous pixels. Still apply focus, interaction state and other snapshot data. |
| `regions` | Request each rectangle in logical coordinates and replace its pixels at the scaled offset. |
| `full` | Replace the entire image. |

Focus, hover and press can reuse pixels until they change a part’s paint or show a tooltip. `PreviewSession::set_pressed` changes presentation only. Dispatch the action separately. Moving a layer invalidates its old and new bounds. Clock updates include pulsing content. Forma combines nearby rectangles to keep requests bounded and switches to a full repaint when the requested area reaches the canvas area.

In Rust, call `PreviewSession::pixels_hd` for a whole frame or `PreviewSession::pixels` for a region. Both return owned RGBA bytes. Pass the same buffer to `PreviewSession::pixels_into` on later frames. See the complete render and update sequence under `forma_preview::Workbench::into_session` in the [local API reference](README.md#api-reference).

The region uses logical pixels. Each logical pixel covers 3 × 3 physical pixels, so a 128 × 72 region needs `128 * 72 * 3 * 3 * 4` bytes. Invalid bounds or a wrong slice length leave the buffer untouched. Drawing clears the previous contents, including areas that became transparent. Discard the result if drawing fails partway through.

## Measure session updates

Run the native [Criterion benchmark](../crates/preview/benches/session.rs) from the repository root.

```sh
cargo bench --locked -p forma-preview --features build --bench session
# Isolate input updates or painted layers
cargo bench --locked -p forma-preview --features build --bench session -- "retained input"
cargo bench --locked -p forma-preview --features build --bench session -- "painted layers"
```

The benchmarks exclude HTTP and browser drawing. Only the RGBA group samples pixels.

| Group | Measures |
| --- | --- |
| Frame updates | Advance 16 ms and encode a snapshot. Compare the two eight-control cases to isolate 4 MiB of unused images. |
| Retained input | Move, hide or fade one of 400 controls with and without tooltips. |
| Painted layers | Move, redraw or fade retained tiles in 8- and 256-tile scenes. |
| Input map | Resolve 768 targets or compute their keyboard hints. |
| Local feedback | Change focus or hover and serialize the response for 8 or 768 controls. |
| Themed feedback | Alternate hover or press paints on a retained screen with 8 or 192 controls, excluding serialization and display. |
| Pending timers and timer delivery | Render with 4,096 pending messages or measure delivery separately. |
| 100k rows | Build a keyed list, resize shared rows or retain 100 snapshots. |
| World scroll | Move a 32-row hit map by 24 pixels. Compare sharing one resulting frame with independently scrolling 1, 10 or 100 frames. The benchmark excludes Pumpkin, network traffic and display entities. |
| Preview resources | Build, encode and decode the resource bundle. |
| RGBA | Compare owned output, a reusable full buffer and a reusable 128 × 72 region. |

For memory profiling, measure the [native bundle](../crates/preview/src/bundle/mod.rs) before and after dropping the atlas. Count pixel buffers separately. A 2,880 × 1,620 RGBA frame occupies 18,662,400 bytes. One server band at that width uses 1,036,800 bytes.
