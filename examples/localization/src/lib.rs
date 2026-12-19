//! One shared party with independently localized clients.
use forma::{model::EngineError, prelude::*, preview::Workbench};

catalog! {
    pub mod strings {
        strict;
        default "en-US" => "locales/en-US.ftl",
        "ar-EG" => "locales/ar-EG.ftl",
    }
}

#[derive(Clone, Copy)]
enum Action {
    Add,
    Remove,
    Language(Option<&'static str>),
    Public(bool),
    Save,
}

#[derive(Clone)]
struct Party {
    count: u32,
    public: bool,
    name: String,
}

fn update(party: &mut Party, action: Action) -> Effects<Action> {
    match action {
        Action::Add => party.count = party.count.saturating_add(1),
        Action::Remove => party.count = party.count.saturating_sub(1),
        Action::Language(tag) => {
            return Command::SetLocale(tag.map_or(LocalePreference::Auto, |tag| {
                LocalePreference::Fixed(tag.into())
            }))
            .into();
        }
        Action::Public(public) => party.public = public,
        Action::Save => {}
    }
    Effects::none()
}

fn panel_view(party: &Party) -> View<'_, Action> {
    let controls = column([
        text(strings::party()).title(),
        text(strings::welcome(&party.name)),
        text(strings::members(party.count)).height(32),
        row([
            button(strings::remove())
                .width(158)
                .enabled(party.count > 0)
                .on_press(Action::Remove),
            button(strings::add())
                .width(158)
                .primary()
                .on_press(Action::Add),
        ])
        .gap(12),
        switch(strings::public(), party.public, Action::Public).height(36),
        row([
            button(strings::english())
                .width(100)
                .on_press(Action::Language(Some("en-US"))),
            button(strings::arabic())
                .width(100)
                .on_press(Action::Language(Some("ar-EG"))),
            button(strings::follow())
                .width(112)
                .on_press(Action::Language(None)),
        ])
        .gap(8),
    ])
    .gap(14);
    stack([card(controls).padding(24).width(376)])
        .align(Align::Center)
        .justify(Align::Center)
}

/// Create the live preview and resource discovery scenarios.
///
/// # Errors
/// Reports invalid registrations.
pub fn workbench() -> Result<Workbench, EngineError> {
    let app = Program::new(
        || Party {
            count: 3,
            public: true,
            name: "Alex".into(),
        },
        update,
    )
    .localization(&strings::CATALOG)
    .screen("party", panel_view)
    .world_panel_for_viewer(
        "board",
        WorldPanelOptions::interactive(Profile::new(320, 144), ScrollScope::PerViewer),
        |model, _| {
            column([
                text(strings::party()).title(),
                text(strings::members(model.count)).height(32),
                button(strings::add()).on_press(Action::Add).size(128, 36),
            ])
            .align(Align::Center)
            .gap(8)
            .padding(12)
        },
    )
    .native_form_localized(
        "settings",
        |party, locale| {
            forma::model::NativeForm::new(locale.text(strings::party()))
                .toggle("public", locale.text(strings::public()), party.public)
                .submit_label(locale.text(strings::save()))
                .cancel_label(locale.text(strings::cancel()))
        },
        |values| {
            values
                .and_then(|v| v.bool("public").ok())
                .map_or(Action::Save, Action::Public)
        },
    );
    Ok(Workbench::program("Localization", app)?
        .font(include_bytes!("../fonts/Arabic.ttf").to_vec()))
}

#[cfg(target_arch = "wasm32")]
forma::preview::export_wasm!(Workbench, workbench);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prepares_both_languages() -> Result<(), Box<dyn std::error::Error>> {
        use forma::preview::{PreviewBundle, PreviewSession};
        let app = workbench()?;
        let atlas = app.build_atlas()?;
        let mut session = PreviewSession::with_app(app, PreviewBundle::from_atlas(&atlas)?);
        session.render()?;
        session.set_client_locale("ar_eg")?;
        let mut s: serde_json::Value =
            serde_json::from_str(&session.render().map_err(|e| format!("switch: {e}"))?)?;
        assert_eq!(s["direction"], "rtl");
        for label in [
            "إزالة",
            "إزالة",
            "إزالة",
            "دعوة",
            "English",
            "Follow client",
        ] {
            let index = s["frame"]["semantics"]
                .as_array()
                .ok_or("semantics")?
                .iter()
                .find(|n| n["label"] == label && n["target"].is_object())
                .and_then(|n| n["target"]["index"].as_u64())
                .ok_or_else(|| format!("missing {label}"))?;
            session.dispatch(
                s["generation"].as_u64().ok_or("generation")? as u32,
                index as usize,
            )?;
            s = serde_json::from_str(&session.render().map_err(|e| format!("{label}: {e}"))?)?;
        }
        session.open(1)?;
        session.render()?;
        Ok(())
    }
}
