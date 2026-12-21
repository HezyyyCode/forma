# Forma examples

[Create a preview project](../docs/first-project.md) · [UI architecture](../docs/architecture.md) · [Find a control](../crates/forma/README.md#find-a-control)

Install [rustup](https://rustup.rs/) and run a preview from the repository root.

| Example | What to study | Command |
| --- | --- | --- |
| [Quickstart](quickstart/README.md) | A model, messages and a view | `cargo run -p forma-quickstart -- preview` |
| [Themes](themes/README.md) | Custom components and per-player themes | `cargo run -p forma-themes -- preview` |
| [Localization](localization/README.md) | English and Arabic layouts on a shared world board | `cargo run -p forma-localization -- preview` |
| [Material](material/README.md) | Navigation rail, trail selection and light or dark themes | `cargo run -p forma-material -- preview` |
| [Liquid Glass](liquid-glass/README.md) | Translucent menus and a scoped world post effect | `cargo run -p forma-liquid-glass -- preview` |
| [Post effects](post-effects/README.md) | Stack filters, sample depth and reuse the previous frame | `cargo run -p forma-post-effects -- preview` |
| [Demo](demo/README.md) | Navigation, custom drawing and a Pumpkin plugin | `cargo run -p forma-demo -- preview` |

Open [127.0.0.1:4173](http://127.0.0.1:4173). See the [preview guide](../docs/preview.md#run-a-preview) for port selection and restarting after edits.

Run `cargo xtask dist` to [build and verify all examples](../docs/preview.md#build-all-examples). Outputs go to `dist/<example>/` at the repository root.

Each example owns its source code, assets and offline tests.
