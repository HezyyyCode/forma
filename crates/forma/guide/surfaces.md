# Choose a surface

A surface is where a player sees or interacts with a view. Start with the kind of input you need. For example, put a score editor on a screen, keep the score visible on a HUD and show it to nearby players on a world panel.

| Registration | Content | Standard Java client interaction |
| --- | --- | --- |
| `.screen(id, view)` | `View<'_, M>` | Primary and secondary activation, local coordinates, drag, scrolling, focus, shortcuts and tooltips |
| `.hud(id, placement, view)` | `Visual<'_>` | Passive HUD anchored to the viewport |
| `.world_panel(id, options, view)` | `View<'_, M>` | Fixed panels support both mouse buttons, local coordinates, scrolling and private hints. A `Profile` selects shared scrolling. |
| `.native_dialog(id, mode, view)` | `View<'_, M>` | Minecraft cursor with primary confirmation. Select `NativeDialogMode::Snapshot` or `NativeDialogMode::Live { exit }`. |
| `.native_form(id, build, submit)` | `NativeForm` | Native fields. The callback receives `Some(FormValues)` on submit and `None` on cancel. |

A **page** occupies the foreground navigation slot. Open a screen, native dialog or native form with `Command::OpenPage`. A HUD is a passive display pinned to the viewport with `HudPlacement`. A world panel is mounted at a position in a dimension. Both can outlive the page that configured them.

Use `modal(body)` to isolate input within the current view. Its `Scrim` shades the background. Use `canvas(draw)` to draw inside a view. Neither widget creates a new page.

A snapshot native dialog keeps its opening bindings. A live native dialog redraws with the model and requires a visible exit identified by its full `NodeId`. Activating the exit closes the page directly. Native forms use Minecraft's own input fields. Use `native_form_localized` to receive the active localizer. Each registration has a `_for_viewer` variant.

## Share a model across surfaces

Consider one match with three surfaces. A player presses **Edit** on the world panel to open a screen. **Add point** changes the score. The screen, HUD and panel all read that score. The player who opened the screen owns its navigation history.

This small program uses one counter. `score` returns a passive `Visual` that the HUD accepts directly. `.into_view()` embeds the same label next to a button on the two interactive surfaces.

```rust
use forma::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    Edit,
    AddPoint,
}

fn update(points: &mut Model<'_, u8>, msg: Msg, _: UpdateContext) -> Effects<Msg> {
    match msg {
        Msg::Edit => Command::OpenPage("match".into()).into(),
        Msg::AddPoint => {
            if *points.read() < 99 {
                *points.write() += 1;
            }
            Effects::none()
        }
    }
}

fn score(points: &u8) -> Visual<'_> {
    text(points.to_string()).font(Font::baked_charset("0123456789"))
}

pub fn program() -> Program<u8, Msg> {
    let board = WorldPanelOptions::interactive(Profile::new(180, 96), ScrollScope::PerViewer);
    Program::with_model(|| 0, update)
        .screen("match", |points| {
            column([
                score(points).into_view(),
                button("Add point").enabled(*points < 99).on_press(Msg::AddPoint),
            ]).gap(8)
        })
        .hud("score", HudPlacement::default(), score)
        .world_panel("board", board, |points| {
            column([score(points).into_view(), button("Edit").on_press(Msg::Edit)]).gap(8)
        })
}

fn main() -> Result<(), EngineError> {
    let app = program();
    app.validate()?;
    let mut game = app.store();
    let other_game = app.store();

    let commands = game.update(&app, Msg::Edit);
    commands.validate(&app, app.surface("board")?.id())?;
    assert_eq!(commands.into_iter().next(), Some(Command::OpenPage("match".into())));
    assert_eq!(*game.model(), 0);
    assert_eq!(game.revision(), 0);

    let _ = game.update(&app, Msg::AddPoint);
    assert_eq!(*game.model(), 1);
    assert_eq!(game.revision(), 1);
    assert_eq!(*other_game.model(), 0);
    Ok(())
}
```

The `main` function tests two decisions directly. `Edit` requests navigation without waking other players. `AddPoint` requests a write only while the score is below 99. A direct `Store::update` returns commands to its caller. In a running app the host stages and validates the whole batch before publishing a new score.

### Try the same program in the workbench

In the Audio panel preview project, copy everything above `fn main` into `src/score.rs`. In `src/main.rs`, replace `mod audio;` with `mod score;` and pass `score::program()` to `Workbench::program`. Keep the CLI’s existing `main` function.

Run `cargo run -- preview`. Select **board** in **Views**, press **Edit**, then press **Add point**. Select **score** and **board** to confirm that both display `1`. Switch players to inspect the same score from another connection.

On Pumpkin, keep one `ProgramHost` per match. Mounting `match`, `score` and `board` through that host shares the model. The plugin still chooses which players see the HUD, who may edit and where to place the board.

## Check the bindings

`Program::validate` checks registrations without constructing every model and view. When a surface resolves, Forma checks its actual bindings, including inactive width alternatives. An unsupported binding or paint feature produces `EngineError::Unsupported` with the node path, feature and surface.

The button below works on a screen. Reusing it in a native dialog would leave **Details** unreachable because the dialog only supports primary confirmation. This test catches the problem before starting a server.

```rust
use forma::prelude::*;

fn actions(_: &()) -> View<'_, &'static str> {
    button("Join").key("join").on_press("join").on_secondary("details")
}

let app = Program::new(|| (), |_, _| {})
    .screen("lobby", actions)
    .native_dialog("invite", NativeDialogMode::Snapshot, actions);
app.validate()?;
let session = Session::default();
let _ = app.surface("lobby")?.resolve(&(), app.appearance(), &session)?;
let invite = app.surface("invite")?.resolve(&(), app.appearance(), &session);
assert!(matches!(invite, Err(EngineError::Unsupported { node, .. }) if node == "join"));

let dialog = row([
    button("Join").on_press("join"),
    button("Details").on_press("details"),
]);
let _ = dialog.resolve_for(app.appearance(), session.viewports(), Capabilities::NATIVE_DIALOG)?;
# Ok::<(), EngineError>(())
```

Give an essential action a reachable control on every surface, as the two-button dialog does here. Some enhancements can disappear without changing the action. `.optional_tooltip(...)` omits a hint on a surface without hover. `.optional_focus_group()` groups controls only when the host supports keyboard navigation. Use `.tooltip(...)` and `.focus_group()` when those capabilities are required.

`View::resolve` alone checks a fresh screen. Use `Surface::resolve` for a registered surface or `View::resolve_for` when testing capabilities directly.

## Localized views

Register a Fluent catalog with `Program::localization`. Use typed messages directly in widgets, such as `text(strings::members(party.count))`. A localized form receives a `Localizer` for its title, field labels and buttons. Keep the submission keys stable across languages.

Run `cargo run -p forma-localization -- preview` to compare the same world panel in English and Arabic. The `examples/localization` walkthrough covers catalog generation, font preparation, right-to-left layout and language preferences per connection.
