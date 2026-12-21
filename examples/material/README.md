# Material expedition menu

Run `cargo run -p forma-material -- preview` and open [the workbench](http://127.0.0.1:4173). Pick a trail, save it, sort by duration and open **Saved**. Use **Settings** to switch to a dark theme or change motion, contrast and volume. **Resume game** closes the screen.

The Material 3 inspired layout combines a navigation rail, a geometric landscape, a segmented sort control and a confirmation dialog. [Menu code](src/menu.rs) owns the palette and layout. [Menu state](src/model.rs) handles route selection and preferences. Each Pumpkin connection gets its own program store. The trail and volume settings demonstrate application state and do not alter the world or client audio.

Run `cargo xtask dist material` to build and verify the offline player, resource pack and native plugin in `dist/material/`. Follow the [Pumpkin installation guide](../../docs/plugin.md#build-and-install-a-bundle) with the matching pack and plugin. Open the menu with `/materialmenu`.

The preview uses the [bundled Noto Sans SC font](fonts/OFL.txt).
