# Building views with Forma

[UI architecture](../../docs/architecture.md) · [Plugin setup](../../docs/plugin.md) · [Preview and export](../../docs/preview.md) · [Rust API](../../docs/README.md#api-reference)

Import `forma::prelude::*`. The view reads the model, controls emit messages and `update` changes the model for the next view.

## Build a working program

Each exercise starts from the [preview project](../../docs/first-project.md).

1. [Add a volume slider](guide/model.md) to the [Quickstart](../../examples/quickstart/README.md). Mute the audio and check that the previous volume survives.
2. [Run a scoreboard](guide/surfaces.md#share-a-model-across-surfaces) with a screen, a HUD and a world panel. Edit the score on one surface and read it on the others.
3. [Build a two-player lobby](guide/players.md) with one checkbox per player and a shared count. Test a reconnect to see which state survives.
4. [Translate the score](guide/localization.md) using the [English](guide/locales/en-US.ftl) and [Spanish](guide/locales/es-ES.ftl) message files. Change one player’s language while both watch the same number.

## Find a control

The links open Rust examples. The last column lists related [Demo pages](../../examples/demo/README.md#preview-the-demo-in-a-browser). Open them in **Views** or run `/forma demo <key>` on [Pumpkin](../../examples/demo/README.md#install-on-pumpkin).

| What you need | Controls and example | Demo key |
| --- | --- | --- |
| Send a message or edit a value | [`button`, `switch`, `slider`](guide/model.md#add-the-slider), [`checkbox`, `toggle_button`, `stepper`](guide/components.md#wire-controls-to-an-update), [`toggleable`, `choice_group`, `slider_with`](guide/components.md#compose-custom-controls) | `buttons` |
| Choose one item or reveal a branch | [`tabs`, `radio_group`, `segmented_control`, `accordion`, `tree`](guide/components.md#choose-by-key-or-by-position) | `selection` |
| Arrange or group children | [`column`, `row`, `panel`, `grid`, `table`, `spacer`, `divider`](guide/layout.md#allocate-space-from-the-outside-in), [`stack`, `card`](guide/model.md#add-the-slider) | `flex`, `grid` |
| Adapt to narrow widths | [`flow`, `split_pane`, `at_width`](guide/layout.md#adapt-to-the-width-the-parent-assigns) | `grid` |
| Show a menu | [`select`, `menu`, `menu_item`](guide/overlays.md#open-and-close-a-dropdown), [`popover`, `context_menu`](guide/overlays.md#choose-where-a-popup-appears) | `popover` |
| Confirm an action or report a result | [`modal`, `tooltip`, `alert`, `loading`, `toast`](guide/overlays.md#confirm-a-destructive-action), [`badge`](guide/components.md#compose-custom-controls) | `modal` |
| Browse data | [`list`](guide/scrolling.md#make-a-roster-scroll), [`virtual_list`, `Selection`](guide/scrolling.md#select-rows-across-a-large-list), [`scroll_view`, `scroll_bar`, `scroll_indicator`](guide/scrolling.md#link-a-scrollbar-to-its-viewport) | `scroll` |
| Display a number or countdown | [`progress_bar`, `progress_ring`](guide/motion.md#show-a-measurement-or-countdown) | `progress` |
| Use game textures and player heads | [`icon`, `icon_button`, `avatar`, `item_slot`, `item_grid`](guide/drawing.md#make-an-inventory-cell-interactive) | `market` |
| Draw a label, bitmap or custom control | [`text`](guide/drawing.md#choose-the-text-source), [`image`](guide/drawing.md#draw-a-packaged-image-or-vector), [`canvas`](guide/drawing.md#draw-and-hit-test-a-custom-control), [`static_layer`](guide/resources.md#precompute-a-decorative-layer) | `typography`, `vectors` |

## Connect the pieces

| Task | Start here |
| --- | --- |
| Reuse a component in several places | [Map child messages and keep stable keys](guide/components.md#reuse-one-component-in-several-places) |
| Follow a click after rows move | [Trace a key to its action](guide/resolution.md#follow-a-row-through-a-reorder) · [Choose a resolution entry point](guide/resolution.md#pick-a-resolution-entry-point) |
| Create a control that inherits its parent’s settings | [Compose child views](guide/resolution.md#choose-how-to-build-a-component) · [Embed an owned drawing](guide/resolution.md#embed-an-owned-drawing) |
| Customize colors, size or accessibility | [Style a button](guide/layout.md#style-a-component) · [Resize a switch](guide/layout.md#adjust-a-switch-without-resizing-its-label) · [Choose a theme per player](guide/layout.md#choose-a-theme-per-player) |
| Collect player input | [Pointer and keyboard events](guide/interaction.md) · [Native dialogs and form validation](guide/native.md) |
| Save changes, navigate or wait for a timer | [Order and validate commands](guide/interaction.md#run-a-command-after-updating) · [Test a host effect](guide/testing.md#simulate-an-external-action-and-a-timer) |
| Animate a changing value or a new layout | [Motion and playback](guide/motion.md) |
| Translate a view and handle right-to-left text | [Build a Fluent catalog](guide/localization.md) · [English and Arabic walkthrough](../../examples/localization/README.md) |
| Fix missing artwork or a label that only appears after a click | [Prepare conditional content](guide/resources.md#include-states-the-first-frame-cannot-show) · [Validate the pack](../../docs/preview.md#validate-and-build-a-resource-pack) |
| Test, inspect and debug a screen | [Automated preview tests](guide/testing.md) · [Live inspector](../../docs/preview.md#inspect-a-frame) |

## Run the examples

The chapters also appear in [`forma::guide`](../../docs/README.md#api-reference). Rustdoc hides test setup lines prefixed with `# ` in the Markdown source.

Run all chapters, including native preview tests, from the repository root.

```sh
cargo test --locked -p forma --features preview-build --doc
```
