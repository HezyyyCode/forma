# Liquid Glass expedition menu

Run `cargo run -p forma-liquid-glass -- preview` and open [the workbench](http://127.0.0.1:4173). Choose a trail, save it and open **Saved**. **Settings** controls transparency, contrast, motion and the example volume. **Resume game** closes the screen.

The controls follow the interaction described in [Apple’s Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/). Toggle **Shortest first** on the first screen. The handle lifts above the rail, becomes transparent, then settles back to white. Click again during travel to reverse it. The active tab expands slightly while sliding. Hold a switch or drag the music slider to see the track through the lens. **Reduce motion** disables those transitions.

The [control artwork](src/art.rs) is generated at build time. Switches and tabs use eight precompiled cells each. The transition clock selects the cell and moves it at full resolution. The panel tints and selected row are also compiled once, which keeps large translucent paths out of the component stream. The lens rim, reflections and contact shadow are baked into transparent images. The underlying track is live, but the lens cannot resample or distort other HUD elements. The world effect runs before Forma draws the controls.

The workbench and Pumpkin run the same [menu](src/menu.rs). In the live or offline preview, change **Backdrop** to check the transparent areas and the tint of each pane. The workbench applies the [same glass shader](src/glass.fsh) to the selected backdrop. Choose **Depth test** for a moving scene. In Minecraft the world supplies the background.

## Run on Pumpkin

Run `cargo xtask dist liquid-glass`. Install the matching plugin and resource pack from `dist/liquid-glass/` using the [Pumpkin installation guide](../../docs/plugin.md#build-and-install-a-bundle). Open the menu with `/glassmenu`. Each connection has an independent program store. The example settings do not change client audio or teleport the player.

On the supported Minecraft client, the plugin requests `expedition:glass` for this screen only. Two 480 × 270 passes blur the world. The final pass uses the same [pane rectangles](src/glass.rs) as the tab bar, trail panel and resume button for refraction and edge highlights, then restores the result to the main target. Forma draws the interactive controls separately. No client mod is required.

**Reduce transparency** and **High contrast** use solid panes, keep the handles white while pressed and release the effect. Closing the page, replacing it or unloading the plugin also releases any effect it added. The source pack and server plugin must match. Other resource packs and client graphics settings can affect the result. For a client check, try wide and tall windows, toggle transparency on a bright and dark background, then close the page and verify the original world returns.

The preview uses the [bundled Noto Sans SC font](fonts/OFL.txt).
