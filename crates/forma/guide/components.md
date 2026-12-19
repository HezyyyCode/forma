# Components and state

Pass each control its current value and decide how to handle the next one in `update`.

| Control | What you pass in | What it sends |
| --- | --- | --- |
| `button`, `icon_button` | `.on_press(Msg::Save)` | A copy of the message on each activation |
| `switch`, `checkbox`, `toggle_button` | Current `bool` and a message constructor | The next `bool` |
| `slider`, `stepper` | Inclusive range, current `u32` and a message constructor | A value within the range |
| `tabs`, `radio_group`, `segmented_control` | Keyed labels, selected key and a message constructor | The chosen key |
| `accordion` | Header, expanded flag, body and a message constructor | The next expanded flag |

A slider defaults to 128 logical pixels. Set `.width(180)`, `.width(Size::Percent(75))` or `.width(Size::Fr(1))` to resize the track and its hit region together. A fixed world panel accepts clicks. A screen also accepts drags and directional keys. Use a stepper in a native dialog.

Set `.enabled(false)` to disable a subtree or `.loading(true)` to mark it busy. `.selected(true)` marks a selected control. `.visible(false)` hides content while retaining its layout. Omit the view from the child iterator to reclaim its space.

## Wire controls to an update

A checkbox proposes the next `bool`. The model stores it. On the next frame, the view reads that value and enables or disables the team size stepper.

```rust
use forma::prelude::*;

#[derive(Clone)]
struct Rules { teams: bool, size: u32, ranked: bool }

#[derive(Clone)]
enum Msg { Teams(bool), Size(u32), Ranked(bool) }

fn update(rules: &mut Rules, msg: Msg) {
    match msg {
        Msg::Teams(on) => rules.teams = on,
        Msg::Size(n) if rules.teams => rules.size = n.clamp(2, 8),
        Msg::Size(_) => {},
        Msg::Ranked(on) => rules.ranked = on,
    }
}

fn rules_view(rules: &Rules) -> View<'_, Msg> {
    column([
        checkbox("Use teams", rules.teams, Msg::Teams),
        stepper(2..=8, rules.size, Msg::Size).enabled(rules.teams),
        toggle_button("Ranked", rules.ranked, Msg::Ranked),
    ]).gap(8)
}

let app = Program::new(|| Rules { teams: true, size: 4, ranked: false }, update)
    .screen("rules", rules_view);
let mut store = app.store();
let _ = store.update(&app, Msg::Teams(false));
let _ = store.update(&app, Msg::Size(8));
assert_eq!(store.model().size, 4);
let _ = rules_view(store.model()).resolve(app.appearance())?;
# Ok::<(), EngineError>(())
```

Disabling teams preserves the previous size. The guard in `update` ignores size changes while teams are off, including messages sent directly to the store.

## Reuse one component in several places

A channel only needs to report a boolean. Its parent knows which channel changed and maps that boolean into an application message.

```rust
use forma::prelude::*;

enum Msg {
    Mute(u8, bool),
}

fn channel(name: &str, muted: bool) -> View<'_, bool> {
    column([text(name), switch("Mute", muted, |next| next).key("mute")])
}

fn mixer(lines: &[(u8, String, bool)]) -> View<'_, Msg> {
    row(lines.iter().map(|(id, name, muted)| {
        let id = *id;
        channel(name, *muted)
            .key(id)
            .map(move |value| Msg::Mute(id, value))
    }))
    .key("mixer")
}

let lines = [(7, String::from("Music"), false)];
let mixer = mixer(&lines).resolve(&Theme::dark())?;
let mute = &mixer.tree().children[0].children[1];
assert_eq!(mute.key, "mixer/7/mute");
let action = mute.action.and_then(|id| mixer.bindings().get(id));
assert!(matches!(action.map(|b| b.dispatch(&Input::Confirm)),
    Some(forma::model::Response::Message(Msg::Mute(7, true)))));
# Ok::<(), EngineError>(())
```

`.map` translates the child's boolean into a message that identifies the channel. `.key(id)` keeps that channel's focus and scroll position attached to its identity when the list moves.

- The switch in channel 7 has the path `mixer/7/mute`. Build it with `NodeId::new("mixer").child(7).child("mute")`.
- Give siblings unique, nonempty keys. Different channels can each have a child named `mute`. An empty key or a duplicated active path fails resolution.
- Unkeyed children use positions such as `@0`. Use them when order is fixed. Explicit key segments escape `%`, `/` and `@` automatically.

## Compose custom controls

A label can itself be a view. The row and count badge below form one button. The explicit label includes the current unread count.

```rust
use forma::prelude::*;

#[derive(Clone)]
enum Msg {
    OpenInbox,
}

fn inbox(count: u16) -> View<'static, Msg> {
    let caption = row([text("Inbox"), badge(count.to_string())]).gap(6);
    button(caption)
        .label(format!("Inbox, {count} unread"))
        .primary()
        .on_press(Msg::OpenInbox)
        .optional_tooltip(text("Show unread messages"))
}

let button = inbox(3).resolve(&Theme::dark())?;
assert_eq!(button.tree().semantic_label().as_deref(), Some("Inbox, 3 unread"));
assert!(button.tree().action.is_some());
# Ok::<(), EngineError>(())
```

Use `Visual<'_>` for decorations and HUD content. Embed it in an interactive parent with `visual.into_view()`.

| Component needs | API |
| --- | --- |
| Custom paint | `.draw(...)` |
| Inherited theme, control state, identity or viewport | `View::compose` with `ctx.node()` for a leaf or `ctx.child(slot, view)?` for a child |
| An existing owned drawing | `View::from_node` scopes the node’s local references |

## Choose by key or by position

`tabs`, `radio_group` and `segmented_control` receive pairs of keys and views, the selected key and a message constructor. Keys can be any owned, comparable, cloneable value that implements `Display` and is safe to share between threads. Ensure their displayed forms are unique. Use numeric positions when order is fixed.

```rust
use forma::prelude::*;

enum Msg {
    Choose(&'static str),
}

fn folders(active: &'static str, unread: u16) -> View<'static, Msg> {
    tabs(
        [
            (
                "inbox",
                row([text("Inbox"), badge(unread.to_string())]).gap(4),
            ),
            ("archive", text("Archive")),
        ],
        active,
        Msg::Choose,
    )
}

let tabs = folders("archive", 3).resolve(&Theme::dark())?;
assert!(!tabs.tree().children[0].state.selected);
assert!(tabs.tree().children[1].state.selected);
# Ok::<(), EngineError>(())
```

Use `tabs` to change the visible page of a panel, `segmented_control` for a compact mode selector and `radio_group` for a vertical list. These controls mark a choice. Your view still chooses the content that follows it.

```rust
use forma::prelude::*;

#[derive(Clone)]
enum Msg { Mode(&'static str), Details(bool) }

fn settings(mode: &'static str, expanded: bool) -> View<'static, Msg> {
    let choices = || [("solo", text("Solo")), ("team", text("Team"))];
    let picker = radio_group(choices(), mode, Msg::Mode)
        .at_width(240, segmented_control(choices(), mode, Msg::Mode));
    let hint = if mode == "team" { "Invite a teammate" } else { "Play alone" };
    column([
        picker,
        tree([accordion("Rules", expanded, text(hint), Msg::Details).key("rules")]),
    ])
}

let tree = settings("team", true).resolve(&Theme::dark())?;
assert_eq!(tree.tree().children.len(), 2);
# Ok::<(), EngineError>(())
```

Each width needs fresh labels because resolution consumes each `View`. Both pickers read `mode`. Save the `bool` from `Msg::Details` to keep the disclosure open. For multiple branches, store the expanded IDs in a set.

A collapsed accordion omits its body. Supply a `Program::sample` with each distinct hint visible so the pack includes both labels.
