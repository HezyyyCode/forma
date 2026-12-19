//! A single setting shared by a switch and a reset button.
use forma::prelude::*;

/// Actions sent by the two controls.
#[derive(Clone, Copy)]
pub enum Msg {
    /// Set the switch to the requested value.
    SetMuted(bool),
    /// Restore the initial setting.
    Reset,
}

fn update(muted: &mut bool, msg: Msg) {
    *muted = match msg {
        Msg::SetMuted(value) => value,
        Msg::Reset => false,
    };
}

fn view(muted: &bool) -> View<'_, Msg> {
    let controls = column([
        text("Audio").title(),
        switch("Mute music", *muted, Msg::SetMuted).height(32),
        button("Reset")
            .height(38)
            .enabled(*muted)
            .on_press(Msg::Reset),
    ])
    .gap(16);

    stack([card(controls).padding(20).width(320)])
        .align(Align::Center)
        .justify(Align::Center)
}

/// Start with music unmuted and show one settings panel.
pub fn program() -> Program<bool, Msg> {
    Program::new(|| false, update)
        .theme(Theme::dark())
        .screen("audio", view)
}
