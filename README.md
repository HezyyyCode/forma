# Forma

[![CI](https://github.com/noctiro/forma/actions/workflows/ci.yml/badge.svg)](https://github.com/noctiro/forma/actions/workflows/ci.yml) [![Rust 1.98+](https://img.shields.io/badge/Rust-1.98%2B-934d18)](rust-toolchain.toml) [![MPL 2.0](https://img.shields.io/badge/license-MPL--2.0-blue)](LICENSE)

Forma is a Rust UI library for [Pumpkin plugins](docs/plugin.md) targeting **Minecraft Java Edition 26.4**. Build screens, HUDs, world panels, native dialogs and forms. Players use the standard client with a resource pack. No client mod is required.

[![Forma Demo dashboard in the browser preview, with a world map, skill tree, market, Snake, icon editor and match controls](docs/demo.png)](#try-the-demo)

[Try the Demo](#try-the-demo) · [Run on Pumpkin](#run-on-pumpkin) · [Explore the UI architecture](docs/architecture.md)

## Try the Demo

Run the browser preview from the repository root with [rustup](https://rustup.rs/). The [workspace toolchain](rust-toolchain.toml) includes the WebAssembly target. The preview runs without Minecraft or Pumpkin.

```sh
cargo run -p forma-demo -- preview
```

Open the [Demo dashboard](http://127.0.0.1:4173).

| Capability | Try it in the Demo |
| --- | --- |
| Interactive screens | Open **World map**, pan with **WASD** and place two pins to measure the distance in blocks. |
| Custom drawing and pointer input | In **Icon editor**, drag across the pixel grid. Leave the editor and come back to see your drawing. |
| World panels and HUDs | Open **World panel settings** from the layers icon. Pin **Score HUD**, edit the shared score and compare **Matchday panel** and **Score HUD** in **Views**. |
| Native dialogs and forms | In **Views**, open **Guild Form** to enter a name, set a level and select a region. Open **Tempo** to see a live dialog. |
| Per-player settings | Use the globe to switch to Simplified Chinese, then switch players in the workbench to compare their language choices. |

The [workbench](docs/preview.md#inspect-a-frame) shows layout, hit regions and focus. It simulates player connections and world placement. Native text uses a bitmap font. Items and player skins use placeholders.

## Run on Pumpkin

Use the [pinned Pumpkin revision](docs/plugin.md#build-requirements). Match the server’s Rust toolchain, operating system and architecture. With Rust installed, build from the repository root.

```sh
cargo xtask dist demo
```

[Install the plugin and matching resource pack](examples/demo/README.md#install-on-pumpkin) from `dist/demo/`. Players can enable `forma.zip` locally or [download it from the server](docs/plugin.md#deliver-the-resource-pack). Join the server and run `/forma` to open the dashboard.

To test multiplayer behavior, run `/forma demo match` to change the shared score. Each player can pin that score to their own HUD. The dashboard’s **Match control** card keeps a separate personal score.

## Documentation

[Documentation](docs/README.md) · [Examples](examples/README.md) · [Demo walkthrough](examples/demo/README.md#preview-the-demo-in-a-browser) · [Control index](crates/forma/README.md#find-a-control) · [Rust API](docs/README.md#api-reference)

[Create a preview project](docs/first-project.md) or [add a UI to your plugin](docs/plugin.md).

## Contributing

[Changelog](CHANGELOG.md) · [Report a security issue](SECURITY.md) · [Contributor guide](CONTRIBUTING.md) · [Source map](docs/development.md) · [Workspace checks](docs/development.md#development-checks)

## License

Forma source code is licensed under the [Mozilla Public License 2.0](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for fonts, data and plugin distribution requirements.
