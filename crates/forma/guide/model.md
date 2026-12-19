# From model to action

The Quickstart panel stores a single `bool`. Add a volume slider by keeping `muted` and `volume` together in an `Audio` model. Muting should disable the slider and preserve its last value.

## Follow the data

1. `initial` gives the player an unmuted panel at 50% volume.
2. `view` reads the model. Moving the slider sends `Msg::SetVolume`, and toggling the switch sends `Msg::SetMuted`.
3. `update` changes only the requested field. On the next view, `.enabled(!audio.muted)` decides whether the slider accepts input. Only `Reset` restores both fields.

## Add the slider

In the Audio panel preview project, replace `src/audio.rs` with the code below and run `cargo run -- preview`. To try the same change in Quickstart, edit `examples/quickstart/src/audio.rs` and run `cargo run -p forma-quickstart -- preview` from the repository root.

```rust
use forma::prelude::*;

/// Settings shown by the Audio panel.
#[derive(Clone)]
pub struct Audio {
    muted: bool,
    volume: u32,
}

/// Changes requested by the controls.
#[derive(Clone, Copy)]
pub enum Msg {
    /// Enable or disable muting.
    SetMuted(bool),
    /// Set the volume as a percentage.
    SetVolume(u32),
    /// Restore both defaults.
    Reset,
}

fn initial() -> Audio {
    Audio {
        muted: false,
        volume: 50,
    }
}

fn update(audio: &mut Audio, msg: Msg) {
    match msg {
        Msg::SetMuted(value) => audio.muted = value,
        Msg::SetVolume(value) => audio.volume = value,
        Msg::Reset => *audio = initial(),
    }
}

fn view(audio: &Audio) -> View<'_, Msg> {
    let controls = column([
        text("Audio").title(),
        switch("Mute music", audio.muted, Msg::SetMuted).height(32),
        slider(0..=100, audio.volume, Msg::SetVolume)
            .width(180)
            .enabled(!audio.muted),
        button("Reset").height(38).on_press(Msg::Reset),
    ])
    .gap(16);

    stack([card(controls).padding(20).width(320)])
        .align(Align::Center)
        .justify(Align::Center)
}

/// Register the Audio panel with its initial settings.
pub fn program() -> Program<Audio, Msg> {
    Program::new(initial, update).screen("audio", view)
}
```

## Check the result

Try it at [127.0.0.1:4173](http://127.0.0.1:4173).

| Action | Message | What the next view shows |
| --- | --- | --- |
| Drag to 75% | `Msg::SetVolume(75)` | The slider fills 75% of the track. |
| Turn on **Mute music** | `Msg::SetMuted(true)` | The slider stays at 75% and becomes disabled. |
| Click **Reset** in the card | `Msg::Reset` | The switch turns off and the slider returns to 50%. |

`Program::new(initial, update)` stores the model factory and the update function. `.screen("audio", view)` registers a named surface. The return type `View<'_, Msg>` lets the declaration borrow from `Audio` and emit `Msg` values.
