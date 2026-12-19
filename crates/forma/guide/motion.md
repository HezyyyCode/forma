# Animate state changes

Use a transition for a change between two model values, a progress clock for a timer and an animation clip for a sequence such as an entrance or exit.

Light and dark themes use 150 ms control transitions, 100 ms interaction feedback, 180 ms value changes and 150 ms navigation. Press feedback takes at most 50 ms. Sliders follow pointer input directly. Set individual timings in `MotionSettings`, override a part with `PartStyle::transition`, or use `theme.with_motion(MotionSettings::immediate())` for reduced motion. Playback and countdown clocks still report application time.

## Show a measurement or countdown

Use `progress_bar(Progress::ratio(value, max))` for measurements and `progress_ring(Progress::countdown(remaining, total))` for a timer. Zero capacity is empty. A stable key keeps the clock running across unrelated redraws. Pass a new position to seek, use `Progress::fixed(position, total)` to pause, and supply a fresh `.at(now)` to restart the same clock. The anchor uses the host animation clock.

```rust
use forma::prelude::*;
use forma::motion::{Timeline, Tween};
use std::time::Duration;

let second = Duration::from_secs(1);
let countdown = Progress::countdown(45 * second, 60 * second);
let ring = progress_ring::<()>(countdown)
    .customize::<ProgressRingStyle>(|s| s.stroke = Some(4));
let bar = progress_bar::<()>(Progress::ratio(7, 10)).width(160);
let elapsed = Duration::from_millis(250);
assert_eq!(countdown.next_unit(elapsed, second), Some(Duration::from_millis(750)));
let score = Tween::new(0, 100, Timeline { duration: second, ..Default::default() });
let displayed = score.sample(elapsed);
assert!((0..=100).contains(&displayed));
```

For a custom gauge, dedicate a drawing layer to `.value_paint(paint, progress)`. A `ValuePaint` specifies the local rectangle, RGB color and `ValueShape`. Use `Painter::value` for manual sampling. For numeric labels, use `next_unit` to schedule text changes independently.

Custom hosts pass monotonic time to `with_interaction` and schedule the next sample using `next_interaction_change()`. Image replacements switch immediately. Tooltip clips and animated state images start on activation, with a separate clock for each viewer.

## Animate a view entering or leaving

A size transition is explicit. Use `.transition_for(MotionProperty::Size, timing)` for changing pixel or percentage dimensions, including a bar moving to zero.

Use a stable key for an animated element. An `exit` clip plays when the element becomes hidden or leaves the tree. Input stops immediately. Removal retains a drawing snapshot at the last measured bounds for the exit. A new batch of removals replaces the previous batch.

```rust
use forma::prelude::*;

fn status(open: bool, busy: bool) -> View<'static, ()> {
    text("Sync")
        .key("status")
        .visible(open)
        .opacity(if busy { 160 } else { 255 })
        .transition_for(MotionProperty::Opacity, Motion::ease_out_ms(120))
        .enter(Animation::parallel([
            Animation::fade_in(),
            Animation::slide_from_y(8),
        ]).duration_ms(200))
        .exit(Animation::fade_out().duration_ms(100))
}

let view = status(true, false).resolve(&Theme::dark())?;
assert!(view.tree().layer.is_some());
# Ok::<(), EngineError>(())
```

Use `animate` for a relative clip that runs while mounted. A repeated declaration with the same clip keeps its clock. Compose separate channels with `Animation::parallel`, play one clip after another with `Animation::sequence`, or offset start times with `Animation::stagger`. Parallel clips may write the same channel in separate time intervals. Overlapping writes are rejected. A finite clip returns to the declared state when it finishes. For a persistent change, update the model and use `transition`.

## Move or replace content

Keep the same key when an existing row changes position. Use `animate_layout` to animate changes to measured bounds. Use `crossfade` when one piece of content replaces another. Give the two destinations different keys under a stable parent.

When artwork moves between two different paths, assign the old and new declarations the same `shared_element` name. Keep that name unique within each view. Replacing the mount starts a fresh clock.

```rust
use forma::prelude::*;

fn details(expanded: bool) -> View<'static, ()> {
    let title = text(if expanded { "All results" } else { "Summary" })
        .key(if expanded { "all" } else { "summary" }).crossfade();
    let emblem = text("A").key(if expanded { "large" } else { "small" })
        .shared_element("team-emblem").animate_layout(Motion::ease_out_ms(180));
    if expanded { column([title, emblem]) } else { row([title, emblem]) }
        .key("results")
}

for expanded in [false, true] {
    let page = details(expanded).resolve(&Theme::light())?;
    let key = if expanded { "results/large" } else { "results/small" };
    assert_eq!(page.tree().children[1].key, key);
}
# Ok::<(), EngineError>(())
```

## Control playback and handle completion

Send `Command::Animation` to control a mounted clip by its scoped `AnimationId`. The available commands are `Pause`, `Resume`, `Seek`, `Replay`, `Cancel` and `Finish`. Pair `.on_animation(...)` with `.animate(...)` to map a terminal outcome to a message after publication. A finite clip still reports completion under reduced motion. A hidden ancestor suppresses events from its descendants.

A replay request uses the key path of the animated view. In this example the model stores the latest terminal outcome.

```rust
use forma::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Msg { Replay, Ended(AnimationOutcome) }

fn update(last: &mut Option<AnimationOutcome>, msg: Msg) -> Effects<Msg> {
    match msg {
        Msg::Replay => {
            *last = None;
            let id = AnimationId(NodeId::new("page").child("mark"));
            Command::Animation(id, AnimationCommand::Replay).into()
        }
        Msg::Ended(outcome) => { *last = Some(outcome); Effects::none() }
    }
}

let app = Program::new(|| None, update)
    .sample(Some(AnimationOutcome::Finished))
    .screen("status", |last| {
        let label = if last.is_some() { "Done" } else { "Playing" };
        column([
            text("Saved").key("mark").animate(Animation::fade_in().duration_ms(180))
                .on_animation(Msg::Ended),
            text(label),
            button("Replay").on_press(Msg::Replay),
        ]).key("page")
    });
let mut store = app.store();
let replay = store.update(&app, Msg::Replay);
replay.validate(&app, app.surface("status")?.id())?;
let _ = store.update(&app, Msg::Ended(AnimationOutcome::Finished));
assert_eq!(*store.model(), Some(AnimationOutcome::Finished));
# Ok::<(), EngineError>(())
```

In the workbench, pause the clock, press **Replay** and click **Step 50 ms** five times. The fourth step publishes the final frame of the 180 ms clip. The fifth delivers `Finished` and changes **Playing** to **Done**. With reduced motion, one step after **Replay** delivers the event.

On an interactive Pumpkin world panel, each eligible viewer receives the event for the frame they see. A viewer with a private frame receives only its events. The host checks the same interaction range, permissions and binding generation as for other panel input. Use an application timer for a shared state change that must happen exactly once across all viewers. HUD layers, read-only panels and tooltips reject animation callbacks.
