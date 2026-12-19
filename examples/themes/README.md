# Player themes

Run `cargo run -p forma-themes -- preview`, select **Change theme** and move the pointer over the button. The preset name and color swatches follow the active theme. The day preset uses an image on hover. Switch players to check that each player keeps their own choice.

[The program](src/lib.rs) stores player IDs in the model. Its selector reads that model and chooses a registered preset. A custom meter reads its own Rust style type from the current context. The preview registers the button texture once, even though the initial view uses the dark theme.

```sh
cargo run -p forma-themes -- check --full
cargo run -p forma-themes -- export-html
```

Open `dist/themes/index.html` at the repository root. Run `cargo xtask dist themes` for the [complete example](../../docs/preview.md#build-all-examples), including `forma.zip` in the same directory.

See the [theme guide](../../crates/forma/guide/layout.md#style-a-component) for local overrides, interaction states and accessibility.
