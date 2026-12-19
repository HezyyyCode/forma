# Create a preview project

[Documentation](README.md) · [Quickstart example](../examples/quickstart/README.md)

Preview the [Audio panel](../examples/quickstart/src/audio.rs) in a browser without starting Pumpkin. You can [reuse the same panel in your plugin](plugin.md#integrate-forma-into-a-plugin).

## 1. Create the package

Install [rustup](https://rustup.rs/). Start in the root of a Forma checkout named `forma`. These commands create an `audio-panel` directory next to it and copy the toolchain settings, including the WebAssembly target.

```sh
cargo new --bin ../audio-panel
cp rust-toolchain.toml ../audio-panel/
cp examples/quickstart/src/audio.rs ../audio-panel/src/
cd ../audio-panel
```

Add these entries under the existing `[dependencies]` heading in `Cargo.toml`. `forma` provides the UI components and `forma-tools` provides the preview and resource pack commands. If your checkout has a different name, adjust both paths.

```toml
forma = { path = "../forma/crates/forma" }
forma-tools = { path = "../forma/crates/tools" }
```

## 2. Connect the program to the CLI

Replace `src/main.rs` with this file. `Workbench::program` registers the views from `audio::program()`. `Project::workbench` uses that registration for preview and pack validation.

```rust
mod audio;

use forma_tools::{Project, Workbench};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bench = Workbench::program("Audio panel", audio::program())?;
    Project::workbench(bench).run_cli()
}
```

## 3. Check and run

From `audio-panel/`, validate the registered views, then start the server.

```sh
cargo run -- check
cargo run -- preview
```

Open [127.0.0.1:4173](http://127.0.0.1:4173). Turn on **Mute music**. The **Reset** button in the Audio card should become active. Click it to turn the switch off again. Press **Ctrl+C** in the terminal to stop the preview.

## Next steps

- [Add a volume slider](../crates/forma/guide/model.md) in `src/audio.rs`. Run `cargo run -- preview` again and reload the browser to see your changes.
- [Build a scoreboard](../crates/forma/guide/surfaces.md#share-a-model-across-surfaces) in this project and trace [how the screen, HUD and world panel share one model](architecture.md).
- [Inspect a control](preview.md#inspect-a-frame) to see how Forma measured it and where it accepts input.
- [Build a resource pack](preview.md#validate-and-build-a-resource-pack) with `cargo run -- pack`. To list the commands available in your project, run `cargo run -- help`.
