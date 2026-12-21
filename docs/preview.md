# Preview and export

[Documentation](README.md) · [Create a preview project](first-project.md) · [Preview session internals](preview-sessions.md)

Use the workbench to test a program in the browser, inspect a frame or share an offline copy. The preview uses a bitmap font for native text and placeholders for items and player skins. Check those details in Minecraft before shipping.

[Run a preview](#run-a-preview) · [Inspect a frame](#inspect-a-frame) · [Test multiple players](#preview-multiple-players) · [Check and export](#check-and-export) · [Troubleshooting](#troubleshooting)

## Run a preview

From the repository root, run the [Demo](../examples/demo/README.md#preview-the-demo-in-a-browser) or choose another [example](../examples/README.md).

```sh
cargo run -p forma-demo -- preview
```

The first run builds the workbench for `wasm32-unknown-unknown`. [Rustup](https://rustup.rs/) installs the target from the [workspace toolchain](../rust-toolchain.toml). Cargo reuses the workbench across examples.

1. Wait for the server address, then open [127.0.0.1:4173](http://127.0.0.1:4173). For a second server, append `--port 4174` and open [127.0.0.1:4174](http://127.0.0.1:4174).
2. Keep the terminal open. All tabs connected to this server share one session. The toolbar **Reset** restarts that session. A **Reset** button inside a view sends an application message.
3. After editing Rust code, stop the server with **Ctrl+C**, run the same command again and reload the page.

### Use Forma in your own project

Inside an example or a [preview project](first-project.md), run `cargo run -- preview`. The `--` separates Cargo options from the program’s arguments.

## Inspect a frame

In **Views**, select a screen. Click a control or press **Tab** to enter the screen, use the arrow keys to move focus and press **Space** to activate a control. Use **Left** and **Right** to adjust a focused slider. Its current value and limits appear in the inspector.

The canvas exposes one spatial toolbar. Switches and checkboxes report their checked state. Toggle buttons and radio choices report a pressed state from `checked`, while page tabs use `selected`. A selected menu command reports itself as the current item. These states remain independent of transient press feedback.

| Question | Where to look |
| --- | --- |
| Why is a control the wrong size? | Enable **Inspect** and click it. Compare the declared size, constraints, bounds and clip. Use **Layers** to inspect its parent. |
| Why does a click miss? | Turn on **Show hit regions**. Check the selected layer's bindings and any layers above it. |
| Where will a key press go? | Enable **Show logical focus**. Press **Esc** to leave inspection and try the key. |
| What changed during an animation? | Under **Activity**, choose **Pause clock**, then **Step 50 ms**. Enable **Show damaged regions** or open **Frame JSON** for details. |

**Workbench theme** and **High contrast** affect the surrounding tools. The program controls the canvas theme. **Reduce motion** settles transitions, selects the first sprite frame and uses static drawing materials. Application timers continue to run. Custom views see the resolved motion setting during composition, including resource discovery. Screen effect selection runs when a screen snapshot is published.

Use **Backdrop** to check transparency against different backgrounds. The workbench places the selected backdrop behind the canvas. It adds no pixels to the program's drawing, resource pack or Component JSON. With [screen effects](post-effects.md) enabled, WebGL2 processes this layer separately from the HUD. **Depth test** adds moving scenery with synthetic depth. Pause and step to inspect a frame. Static backdrops supply far depth. The [Liquid Glass menu](../examples/liquid-glass/README.md) shows how a transparent screen looks over each backdrop.

### Inspect the surface type

The inspector shows **Screen**, **HUD**, **World Panel**, **Native Dialog** or **Native Form**. The snapshot field `presentation` uses the corresponding Rust variant name (`Screen`, `Hud`, `WorldPanel`, `NativeDialog`, `NativeForm`). A screen and a HUD share the viewport selector. Only a screen uses the simulated game cursor. Select a HUD entry to inspect its drawing without sending player input.

### Check HUD coverage

In the live or offline workbench, use **Viewport** to switch between 16:9, 16:10, 4:3 and 21:9. Open a modal and check the four corners, then check HUD layers and controls. The selector repaints the current HUD without resetting the session. Zoom controls display size independently. World panels and forms retain their own geometry. The default pixel export stays at 16:9.

### Test cursor behavior

The **Screen cursor** selector defaults to **Minecraft · 20 Hz**. It uses the program's cursor style and the same automatic [cursor prediction](rendering.md#cursor-presentation) as the game. Choose **System** to follow the browser pointer at its native refresh rate. Preview uses browser coordinates, so the game's rotation sensitivity has no effect here.

In the Minecraft simulation, choose 0, 32 or 64 ms under **Prediction round trip**. This supplies a latency estimate to the predictor. Input is still delivered immediately. Move steadily across empty space and compare the measured pixel and the separate lead readout. The lead clears when you stop, press, enter a control or scroll. **Reduce motion** disables prediction and the latency selector. The simulation runs locally and leaves application time unchanged.

Try **Icon editor** in the Demo. Move from a button onto the drawing grid, then drag outside the grid with the pencil. The crosshair stays with the captured tool until release. A cancelled stroke restores its original pixels. World panels preview the focus marker under the pointer. Native forms and dialogs retain system input.

## Preview multiple players

Run `cargo run -p forma-themes -- preview`. Select **Change theme** for one player, hover over the button and switch players. Each player keeps an independent theme choice in the shared model. The day preset loads a texture used only during hover.

Live tabs share one simulation. Opening another tab joins the current page. Player changes, pause and manual steps are visible in every tab. Background, zoom, viewport and raster inspection remain local. The server stops the clock while all tabs are hidden. Offline files run an independent simulation in each tab.

A program starts with two player slots. Each slot opens on demand and has its own connection, screen history, input focus, form drafts and timers. The model is shared. A world panel follows its declared `ScrollScope`.

| Action | Effect |
| --- | --- |
| **Reconnect** | Replace the connection and keep the player ID. |
| **Disconnect** | Drop the current connection and select another player. |
| **Reset** | Restart the whole session with the initial model. |

If drawing fails, **Retry** renders the accepted state again without repeating your last action. The current player's previous frame stays visible with input disabled. When you change connections the player clears the previous screen, scene and audio immediately.

Run `cargo run -p forma-localization -- preview` to test client languages. The language selector changes the simulated Minecraft setting for one login. An in-app choice can override it until the player selects **Follow client**. A presented native form keeps the language and field bindings it opened with.

See [automated preview tests](../crates/forma/guide/testing.md) to click a button, step a timer and check the next frame from Rust. For a shared model with individual controls, [run the two-player lobby](../crates/forma/guide/players.md#check-with-two-players). The [session reference](preview-sessions.md#player-slots-and-timing) explains how to add more players.

## Check and export

The commands below run from the **Forma repository root**. Inside an example or your own project, omit `-p forma-quickstart`.

### Validate and build a resource pack

```sh
cargo run -p forma-quickstart -- check
cargo run -p forma-quickstart -- check --full
cargo run -p forma-quickstart -- pack
```

For `Project::workbench`, `preview` and `check` cover the opening, first, middle and last lazy windows. Add a specific case with `program.sample_viewport("board", model, NodeId::new("rows"), ScrollTarget::row("Alex", ScrollAlign::Start))`. `check --full`, `pack`, `package` and `export-html` traverse each declared document one viewport at a time, including models registered only through `sample_viewport`. Only the current window needs a render tree. Include conditional models with `Program::sample`. A custom atlas builder defines its own resource coverage.

`Workbench::build_atlas_with(Coverage::Full)` and `validate_with(index, Coverage::Full)` expose the same traversal to other tools. `Workbench::representative_samples()` opts into quick coverage for large datasets whose resources are already covered by an external catalog.

`check` compiles the registered views and samples, decodes the resource index and validates the frames against it. `pack` also writes the Minecraft resource pack to `dist/quickstart/forma.zip`. Use [`package`](plugin.md#build-and-install-a-bundle) in a plugin project to build the matching native library.

### Offline HTML

Export the program, browser player and resources as one file.

```sh
cargo run -p forma-quickstart -- export-html
```

Open `dist/quickstart/index.html` directly in a browser. Export again after changing the app.

For your own project, `export-html` needs three additions.

1. Add an `rlib` and `cdylib` library target. Separate native and WebAssembly dependencies as in the [Quickstart manifest](../examples/quickstart/Cargo.toml).
2. Move the program and workbench factory into the library. Register the browser entry point with [`export_wasm!`](../examples/quickstart/src/lib.rs).
3. Attach [`PreviewExport`](../examples/quickstart/src/main.rs) to the CLI. Omit `.profile("wasm")` outside this workspace to use Cargo's `release` profile. Keep `strip = "none"` so `wasm-bindgen` can read the module's target features.

### Output locations

Every example writes directly into **`dist/<name>/` at the repository root**. Running a command inside an example or from the workspace root gives the same paths. See the [examples](../examples/README.md) for the available names. Cargo's `target/` holds build artifacts, caches and test data. Setting `CARGO_TARGET_DIR` moves those files independently.

| Command | Result in the output directory |
| --- | --- |
| `check` | Reports custom glyphs, standard rectangles, index size, largest drawing JSON size and maximum downsampling step. |
| `pack` | Writes `forma.zip` for Minecraft. |
| `export-html` | Writes a self-contained `index.html`. |
| `package` | Writes the configured [Pumpkin plugin](plugin.md#build-and-install-a-bundle) and `forma.zip` together. |
| `package --shared` | Writes the host, participating plugins and `forma.zip` in a separate `shared/` directory. |

Add `--with-preview` to `pack` or `package` to build the offline player from the same atlas. Add `--with-index` to export `asset-lock.json` and `forma.zip.sha1` alongside `forma.zip`. `Package::from_dir` verifies all three files together. Subsequent builds keep an existing index and checksum pair up to date. If the ZIP changes or an existing configured plugin has a missing or stale bundle marker, `pack` asks you to rebuild with `package` or use a different destination. When the destination already contains `forma.zip`, `export-html` compares the entire ZIP with a freshly staged archive from the current atlas before replacing the page.

When keeping an existing offline preview, `pack` checks the complete page checksum, including the player and WebAssembly module, and validates its embedded index and texture data against the current atlas before replacing the pack. If the page is stale, damaged or missing its checksum, rebuild it with `--with-preview`.

For your own CLI, `Project` derives the directory name from its title. “Audio panel” produces `dist/audio-panel/`. Forma locates the workspace through the first registered plugin or preview manifest. A project without either uses the working directory. Set `Project::out_dir` to override this base. A final directory argument always takes precedence, including for shared bundles. For example, `cargo run -p forma-quickstart -- pack --with-preview dist/audio` creates `dist/audio/forma.zip` and `dist/audio/index.html` relative to the working directory.

### Build all examples

```sh
cargo xtask dist
```

To build one example, append its directory name, such as `cargo xtask dist demo`. The [workspace task](../xtask/src/examples.rs) discovers preview examples and native plugin targets through Cargo metadata. It verifies the runtime indexes, pack hashes, plugin artifacts and player interactions before publishing any selected example.

| File | Use |
| --- | --- |
| `forma.zip` | Enable the resource pack in Minecraft. |
| `libforma_demo.so` (Linux) | [Install the Demo plugin](../examples/demo/README.md#install-on-pumpkin). |
| `libforma_material.so` (Linux) | Open the [Material menu](../examples/material/README.md) with `/materialmenu`. |
| `libforma_liquid_glass.so` (Linux) | Open the [Liquid Glass menu](../examples/liquid-glass/README.md) with `/glassmenu`. |
| `index.html` | Open the interactive preview in a browser. |

To test the exported resources in native Rust sessions, run `cargo xtask parity`. This writes HTML under `target/parity/<name>/` and leaves `dist/` untouched.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| The browser cannot connect | Check the terminal for a build error, port conflict or denied socket. Try another port for a conflict. Use offline HTML if local servers are blocked. |
| Clicking selects a layer | Turn off **Inspect** with **Esc**. |
| The preview still shows old code | Restart the preview and reload the page, or rebuild the offline file. |
| Cargo cannot find `std` for WebAssembly | Run `rustup target add wasm32-unknown-unknown` for the active toolchain. |
| A control fails on a different surface | Check [surface capabilities](../crates/forma/guide/surfaces.md), including inactive width alternatives. |
| A label or image works initially and later reports a missing glyph | Register the font or image, use an appropriate [font for changing text](rendering.md#native-and-baked-text) and add [samples for conditional content](../crates/forma/guide/resources.md#include-states-the-first-frame-cannot-show). |
