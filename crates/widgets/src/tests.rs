use super::*;
use forma_model::{
    Background, Color, Control, Font, Input, NativeAsset, Paint, Response, RichText, Role,
    SoundCue, TextSpan, Theme, Typography,
};

#[test]
fn inherited_appearance_respects_rich_text_overrides_and_sound() {
    let theme = Theme::dark()
        .with_color(Color::Text, 0x123456)
        .with_feedback(forma_model::Feedback {
            click_sound: Some(SoundCue::UI_BUTTON_CLICK),
        })
        .with_typography(Typography {
            size: 21,
            line_height: 26,
            ..Default::default()
        });
    let label = RichText::new()
        .push("Save ")
        .span(TextSpan::new("now").color(0xff0000));
    let view = column([
        checkbox("Sync", true, |_| 1),
        switch("Music", false, |_| 2),
        button(text(label)).on_press(3),
        toast("Saved"),
    ])
    .resolve(&theme)
    .unwrap();
    let rows = &view.tree().children;
    for row in &rows[..3] {
        assert_eq!(row.sound, theme.feedback.click_sound);
        assert_eq!(
            row.children.last().unwrap().style.typography,
            theme.typography(forma_model::TextStyle::Label)
        );
    }
    assert_eq!(rows[3].children[0].style.typography, theme.base_typography);
    assert_eq!(
        rows[2].children[0].paint,
        Some(Paint::Text(
            RichText::new()
                .colored("Save ", 0x123456)
                .colored("now", 0xff0000)
        ))
    );
}

#[test]
fn primary_emphasis_is_independent_of_selection_and_tone() {
    let theme = Theme::default().with_color(Color::Accent, 0x3344ee);
    let view = button("Apply")
        .primary()
        .on_press(1)
        .resolve(&theme)
        .unwrap();
    assert_eq!(
        view.tree().style.appearance.background,
        Some(Background::solid(0x3344ee))
    );
    assert_eq!(view.tree().state, Control::default());
}

#[test]
fn icons_cjk_and_progress_compose_in_both_font_modes() {
    for font in [Font::Native, Font::baked()] {
        let theme = Theme::dark().with_font(font.clone());
        let tree = card(column([
            text("Panel 面板").title(),
            button(row([
                icon(NativeAsset::item("minecraft:item/emerald")),
                text("Confirm 确认"),
            ]))
            .on_press(1),
            progress_bar(forma_model::Progress::ratio(3, 4)),
            item_slot(NativeAsset::item("minecraft:item/diamond"), 64)
                .selected(true)
                .on_press(2),
        ]))
        .resolve(&theme)
        .unwrap();
        let children = &tree.tree().children[0].children;
        assert_eq!(children[0].style.typography.font, font);
        assert_eq!(
            children[3].children[1].style.typography.font,
            font.with_charset("0123456789")
        );
        assert_eq!(children[1].role, Role::Button);
        assert_eq!(children[2].role, Role::Progress);
        for (i, msg) in [(1, 1), (3, 2)] {
            assert_eq!(
                tree.bindings()
                    .get(children[i].action.unwrap())
                    .unwrap()
                    .dispatch(&Input::Confirm),
                Response::Message(msg)
            );
        }
    }
}

#[test]
fn quantities_preserve_local_fonts_and_explicit_roles() {
    let theme = Theme::dark();
    let slot = || item_slot::<()>(NativeAsset::item("minecraft:item/diamond"), 64);
    let view = column([
        slot(),
        slot().font(Font::Native),
        slot().text_style(forma_model::TextStyle::Heading),
    ])
    .font(Font::baked_family("Custom"))
    .resolve(&theme)
    .unwrap();
    let rows = &view.tree().children;
    let quantity = |i: usize| &rows[i].children[1].style.typography;
    let digits = Font::baked_family("Custom").with_charset("0123456789");
    assert_eq!(quantity(0).font, digits);
    assert_eq!(
        quantity(0).size,
        theme.typography(forma_model::TextStyle::Caption).size
    );
    assert_eq!(quantity(1).font, Font::Native);
    assert_eq!(quantity(2).font, digits);
    assert_eq!(
        quantity(2).size,
        theme.typography(forma_model::TextStyle::Heading).size
    );
}

#[test]
fn control_motion_is_default_and_honors_accessibility() {
    use forma_model::{Accessibility, Theme};
    let theme = Theme::dark();
    let toggle = |theme: &Theme| super::switch("Music", true, |v| v).resolve(theme).unwrap();
    assert!(toggle(&theme).tree().children[0].transition.is_some());
    let theme = theme.with_control_motion(forma_model::Motion::new());
    let result = toggle(&theme);
    let knob = &result.tree().children[0].children[0];
    assert!(knob.transition.is_some());
    assert_eq!(
        knob.layer.unwrap().transform,
        forma_model::Affine2::translation(14, 0)
    );
    let still = theme.accessible(&Accessibility {
        reduced_motion: true,
        ..Default::default()
    });
    assert!(toggle(&still).tree().children[0].transition.is_none());
}

#[test]
fn local_theme_reduces_only_its_own_subtree() {
    let theme = Theme::dark();
    let still = theme.clone().with_motion(forma_model::MotionSettings {
        reduced: true,
        ..theme.motion
    });
    let item = || text::<()>("notice").animate(forma_model::Animation::fade_in());
    let tree = column([item().theme(still), item()])
        .resolve(&theme)
        .unwrap();
    assert!(tree.tree().children[0].transition.is_none());
    assert!(tree.tree().children[1].transition.is_some());
}

#[test]
fn disclosure_and_trailing_indicator_follow_the_resolved_state() {
    let theme = Theme::dark().with_style(crate::styles::SwitchStyle {
        label_first: true,
        ..Default::default()
    });
    let view = column([
        accordion("Details", false, text("Visible"), |v| v).expanded(true),
        switch("Music", false, |v| v).checked(true),
    ])
    .resolve(&theme)
    .unwrap();
    let disclosure = &view.tree().children[0];
    assert_eq!(disclosure.children.len(), 2);
    assert!(disclosure.children[0].state.expanded);
    let toggle = &view.tree().children[1];
    assert_eq!(toggle.children[0].role, Role::Label);
    for control in [&disclosure.children[0], toggle] {
        let action = view.bindings().get(control.action.unwrap()).unwrap();
        assert_eq!(action.dispatch(&Input::Confirm), Response::Message(false));
    }
}
