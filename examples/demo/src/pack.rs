use crate::{
    art,
    demo::{
        Action, CATEGORIES, CONTROLS, Demo, DemoPage, PAGES, PageState, Presentation, engine,
        palette::THEMES, simulation::SnakeState,
    },
    matchday, music,
};
use forma::assets::{Atlas, GlyphIndex};
use forma::layout::FontBook;
use forma::model::EngineError;
use forma::render::{CanvasFrame, NativeDialogFrame};

fn permutations(
    state: &Demo,
    slot: u8,
    visit: &mut impl FnMut(&Demo) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    if let Some(field) = state.parameters().get(usize::from(slot)) {
        for index in 0..field.choices.len() {
            let mut next = state.clone();
            next.apply(Action::Set(slot, index as u8))?;
            permutations(&next, slot + 1, visit)?;
        }
    } else {
        visit(state)?;
        if state.page().is_live_screen()
            || matches!(
                state.page().presentation(),
                Presentation::LiveNativeDialog { .. }
            )
        {
            let mut sample = state.clone();
            if sample.page() == DemoPage::Skills {
                sample.apply(Action::Direction(forma::model::Direction::Right))?;
                visit(&sample)?;
                sample.apply(Action::Direction(forma::model::Direction::Left))?;
                sample.apply(Action::ApplySelection)?;
                visit(&sample)?;
            }
            if sample.page() == DemoPage::Map {
                // Six intersecting viewports cover every reusable map tile.
                for x in [-art::MAP_MARGIN, art::MAP_MARGIN] {
                    for y in [-art::MAP_MARGIN, 0, art::MAP_MARGIN] {
                        sample.live.pan = [x, y];
                        visit(&sample)?;
                    }
                }
                sample.live.pan = [0, 0];
                sample.interact(Action::Activate, Some([100, 100]))?;
                visit(&sample)?;
                sample.apply(Action::ApplySelection)?;
                visit(&sample)?;
            }
            if matches!(
                sample.page(),
                DemoPage::Motion | DemoPage::Snake | DemoPage::Tempo | DemoPage::Chart
            ) {
                sample.apply(Action::Pause)?;
                visit(&sample)?;
                sample.apply(Action::Pause)?;
            }
            if matches!(sample.page(), DemoPage::Motion | DemoPage::Tempo) {
                sample.reduced_motion = true;
                sample.apply(Action::Step)?;
                visit(&sample)?;
            }
            if sample.page() == DemoPage::Snake {
                for result in [SnakeState::Lost, SnakeState::Won] {
                    sample.live.snake.get_or_insert_default().result = result;
                    visit(&sample)?;
                }
            }
        }
        if matches!(state.page_state, PageState::IconEditor { ink: 0, .. }) {
            let mut edit = state.clone();
            edit.apply(Action::Clear)?;
            visit(&edit)?;
            edit.apply(Action::Undo)?;
            visit(&edit)?;
            edit.interact(Action::Activate, Some([8, 8]))?;
            visit(&edit)?;
            edit.apply(Action::Direction(forma::model::Direction::Right))?;
            visit(&edit)?;
        }
        let actions: &[Action] = match state.page() {
            DemoPage::Modal => &[
                Action::Press,
                Action::ShowModal,
                Action::Confirm,
                Action::ShowModal,
                Action::Cancel,
            ],
            DemoPage::Activity => {
                for day in 1..7 {
                    let mut sample = state.clone();
                    sample.selection = day;
                    visit(&sample)?;
                }
                &[]
            }
            DemoPage::Overlap => &[Action::Pick(0), Action::Pick(1)],
            DemoPage::Popover => &[Action::Press],
            DemoPage::Buttons
                if matches!(state.page_state, PageState::Buttons { state: 0, .. }) =>
            {
                &[Action::Press]
            }
            DemoPage::Selection => {
                for bits in 0..8 {
                    let mut next = state.clone();
                    next.selection = bits;
                    visit(&next)?;
                }
                &[]
            }
            _ => &[],
        };
        let mut next = state.clone();
        for &action in actions {
            next.apply(action)?;
            visit(&next)?;
        }
    }
    Ok(())
}

fn samples(mut visit: impl FnMut(&Demo) -> Result<(), EngineError>) -> Result<(), EngineError> {
    let mut visit = |state: &Demo| {
        let mut translated = state.clone();
        for locale in crate::msg::CATALOG.locales() {
            translated.locale = locale;
            translated.client_locale = locale;
            visit(&translated)?;
        }
        Ok::<_, EngineError>(())
    };
    // Compile animated and reduced-motion menu layouts, including preferences.
    let mut menu = |mut sample: Demo| {
        for reduced in [false, true] {
            sample.reduced_motion = reduced;
            visit(&sample)?;
            sample.apply(Action::Language)?;
            visit(&sample)?;
            sample.apply(Action::Cancel)?;
            sample.apply(Action::Preferences)?;
            visit(&sample)?;
            sample.apply(Action::Cancel)?;
        }
        Ok::<_, EngineError>(())
    };
    menu(Demo::new(DemoPage::Experiences))?;
    for section in 0..CATEGORIES.len() {
        let mut lab = Demo::new(DemoPage::Lab);
        lab.apply(Action::Category(section as u8))?;
        menu(lab)?;
    }
    menu(Demo::default())?;
    let mut controls = Demo::new(DemoPage::Match);
    visit(&controls)?;
    controls.apply(Action::Score(matchday::Change::North))?;
    controls.apply(Action::Score(matchday::Change::South))?;
    visit(&controls)?;
    let mut world = Demo::new(DemoPage::PanelSettings);
    visit(&world)?;
    for command in [
        crate::demo::displays::Command::Board,
        crate::demo::displays::Command::MoveHere,
        crate::demo::displays::Command::Score,
        crate::demo::displays::Command::Audience,
        crate::demo::displays::Command::Operators,
        crate::demo::displays::Command::Width(crate::demo::displays::Width::Large),
        crate::demo::displays::Command::Angle(crate::demo::displays::Angle::Left),
        crate::demo::displays::Command::Distance(crate::demo::displays::Distance::Far),
    ] {
        world.apply(Action::Display(command))?;
        visit(&world)?;
    }
    let mut player = Demo::new(DemoPage::Music);
    for track in music::Track::ALL {
        player.apply(Action::Music(music::Command::Select(track)))?;
        player.music.advance(track.duration() / 2);
        visit(&player)?;
        player.apply(Action::Music(music::Command::Pause))?;
        visit(&player)?;
        player.apply(Action::Music(music::Command::Stop))?;
        visit(&player)?;
    }
    let mut home = Demo::default();
    home.profile("WWWWWWWWWWW", 123456);
    visit(&home)?;
    home.profile("WWWWWWWWWWWWWWWW", 1234567890);
    for theme in 0..THEMES.len() {
        for contrast in [false, true] {
            for motion in [false, true] {
                home.theme = theme as u8;
                home.high_contrast = contrast;
                home.reduced_motion = motion;
                home.status = crate::msg::blank();
                visit(&home)?;
                home.apply(Action::Refresh)?;
                visit(&home)?;
                home.apply(Action::Preferences)?;
                visit(&home)?;
                home.apply(Action::Cancel)?;
            }
        }
    }
    for section in 0..CATEGORIES.len() {
        let mut lab = Demo::default();
        lab.apply(Action::Open(DemoPage::Lab))?;
        lab.apply(Action::Category(section as u8))?;
        if section as u8 == CONTROLS {
            let mut board = lab.clone();
            for step in 0..=10 {
                board.apply(Action::Set(1, step))?;
                board.apply(Action::Set(0, step % 3))?;
                board.apply(Action::Toggle(step % 3))?;
                board.apply(Action::Contrast)?;
                board.apply(Action::Motion)?;
                visit(&board)?;
            }
            board.apply(Action::Press)?;
            visit(&board)?;
            for action in [
                Action::Reset,
                Action::TogglePopover,
                Action::ShowModal,
                Action::Confirm,
                Action::ShowModal,
                Action::Cancel,
            ] {
                board.apply(action)?;
                visit(&board)?;
            }
        }
        for sample in PAGES
            .iter()
            .filter(|entry| entry.category == Some(section as u8))
        {
            let mut nested = lab.clone();
            nested.apply(Action::Open(sample.page))?;
            permutations(&nested, 0, &mut visit)?;
            permutations(&Demo::new(sample.page), 0, &mut visit)?;
        }
    }
    Ok(())
}

// Sample endpoints and the midpoint. Intermediate values share the same vector templates.
fn music_samples(
    mut visit: impl FnMut(music::Player) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    for track in music::Track::ALL {
        let mut player = music::Player::default();
        player.apply(music::Command::Select(track));
        visit(player)?;
        player.advance(track.duration() / 2);
        visit(player)?;
        player.seek(Some(255));
        visit(player)?;
    }
    Ok(())
}

fn demo_fonts() -> Result<FontBook, EngineError> {
    FontBook::new(
        "en-US",
        [include_bytes!("../fonts/NotoSansSC.otf").to_vec()],
    )
}

/// Compile and seal the demo and matchday resources.
///
/// # Errors
///
/// Reports invalid fonts, assets, sample views or glyph allocations.
pub fn pack_atlas() -> Result<Atlas, EngineError> {
    let fonts = demo_fonts()?;
    let engine = engine(&fonts);
    let mut atlas = Atlas::default();
    art::register(&mut atlas)?;
    matchday::register(&engine, &mut atlas)?;
    samples(|state| {
        match state.page().presentation() {
            Presentation::Screen => {
                CanvasFrame::compile(&engine, &mut atlas, state.screen_view()?.0).map(drop)
            }
            Presentation::NativeDialog | Presentation::LiveNativeDialog { .. } => {
                NativeDialogFrame::compile(&engine, &mut atlas, state.dialog_spec()?).map(drop)
            }
            Presentation::NativeForm => Ok(()),
        }
        .map_err(|error| EngineError::Layout(format!("{:?}: {error}", state.page_state)))
    })?;
    matchday::compile(&engine, &mut atlas)
        .map_err(|e| EngineError::Layout(format!("match resources: {e}")))?;
    music_samples(|player| {
        CanvasFrame::compile(&engine, &mut atlas, music::LAYOUT.place(player.hud())?).map(drop)
    })?;
    atlas.set_text(fonts.into_catalog())?;
    atlas.seal();
    Ok(atlas)
}

/// Render the demo samples and return the largest drawing size in bytes.
///
/// # Errors
///
/// Reports missing resources, invalid layouts or exceeded rendering budgets.
pub fn validate_pack(index: &GlyphIndex) -> Result<usize, EngineError> {
    let extra = matchday::validate(index)
        .map_err(|e| EngineError::Layout(format!("match validation: {e}")))?;
    // The shared score can remain pinned during playback.
    let engine = engine(index.text());
    let score = CanvasFrame::render(
        &engine,
        index,
        matchday::SCORE.place(matchday::score_hud(
            &matchday::Score::SAMPLE,
            crate::msg::CATALOG.default_locale(),
        ))?,
    )?;
    let mut hud_bytes = 0;
    music_samples(|player| {
        let root = music::LAYOUT.place(player.hud())?;
        let strip = CanvasFrame::render(&engine, index, root.clone())?;
        if player.beat() == 0 {
            let resolved = forma::model::Resolved::from(root);
            let now = std::time::Duration::ZERO;
            let tracks =
                forma::render::motion::Tracks::default().retarget(resolved.tree(), now, false)?;
            let (segment, _) = strip
                .client_segment(index, resolved.tree(), &tracks, now, 23999)
                .ok_or(EngineError::InvalidState(
                    "music HUD missing client segment",
                ))?;
            hud_bytes = hud_bytes.max(score.stream().bytes + segment.stream().bytes);
        }
        hud_bytes = hud_bytes.max(score.stream().bytes + strip.stream().bytes);
        Ok(())
    })?;
    validate_samples(|state| match state.page().presentation() {
        Presentation::Screen => {
            let frame = state.screen_frame(index)?;
            let bytes = frame.stream().title_nbt_bytes();
            if bytes > 8192 {
                return Err(EngineError::Budget {
                    kind: "Screen title",
                    actual: bytes,
                    limit: 8192,
                });
            }
            Ok(frame.stream().bytes)
        }
        Presentation::NativeDialog | Presentation::LiveNativeDialog { .. } => {
            Ok(state.dialog(index)?.stream().bytes)
        }
        Presentation::NativeForm => Ok(0),
    })
    .map(|largest| largest.max(extra).max(hud_bytes))
}

fn validate_samples(
    render: impl Fn(&Demo) -> Result<usize, EngineError>,
) -> Result<usize, EngineError> {
    let mut largest = 0;
    samples(|state| {
        let mut state = state.clone();
        for theme in 0..THEMES.len() {
            state.theme = theme as u8;
            for contrast in [false, true] {
                state.high_contrast = contrast;
                let bytes = render(&state).map_err(|error| {
                    EngineError::Layout(format!("{:?}: {error}", state.page_state))
                })?;
                largest = largest.max(bytes);
            }
        }
        Ok(())
    })?;
    Ok(largest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_and_validate_stay_within_budget() {
        let atlas = pack_atlas().unwrap();
        let encoded = atlas.index().encode().unwrap();
        let decoded = GlyphIndex::decode(&encoded).unwrap();
        check_dashboard_limits(&decoded);
        // The six build-time views must cover every reachable tile. Exercise
        // partial pins and a long ruler as the viewport crosses both edges.
        let mut map = Demo::new(DemoPage::Map);
        map.live.start = Some([-1, 0]);
        map.live.marker = Some([511, 319]);
        let range = art::MAP_MARGIN / art::MAP_TILE;
        for x in -range..=range {
            for y in -range..=range {
                map.live.pan = [x * art::MAP_TILE, y * art::MAP_TILE];
                let frame = map.screen_frame(&decoded).unwrap();
                assert!(frame.stream().title_nbt_bytes() <= 8192, "map at {x}, {y}");
            }
        }
        let largest = validate_pack(&decoded).unwrap();
        assert!(
            largest <= 24_576,
            "largest component {largest} exceeded 24 KiB"
        );
    }

    // Check the sealed resources with values outside the initial preview.
    fn check_dashboard_limits(index: &GlyphIndex) {
        let mut demo = Demo::default();
        demo.profile("WWWWWWWWWWWWWWWW", 2_147_483_647);
        demo.live.unlocked = (1 << crate::demo::simulation::NODES.len()) - 1;
        for _ in 0..99 {
            demo.score.apply(matchday::Change::North);
            demo.score.apply(matchday::Change::South);
        }
        for locale in crate::msg::CATALOG.locales() {
            demo.locale = locale;
            for page in [DemoPage::Home, DemoPage::Experiences] {
                demo.open(page);
                let frame = demo.screen_frame(index).unwrap();
                let boxes = frame.layout_boxes();
                let area = |key| boxes.iter().find(|b| b.key == key).unwrap().bounds;
                let score = area("match-score");
                assert!(score.left >= area("match-caption").right());
                assert!(score.right() <= area("match-info").right());
                if page == DemoPage::Home {
                    assert!(area("refresh").right() <= area("profile").right());
                    assert!(area("player").right() <= area("connection").left);
                    assert!(area("online").right() <= area("summary").left);
                }
                assert!(frame.stream().title_nbt_bytes() <= 8192);
            }
        }
    }

    #[cfg(feature = "plugin")]
    #[test]
    fn protocol_packets_fit_limits() {
        use forma::model::Rect;
        use forma_pumpkin::diagnostics::{
            canvas_packet_bytes, native_dialog_packet_bytes, subtitle_packet_bytes,
        };

        let atlas = pack_atlas().unwrap();
        let decoded = GlyphIndex::decode(&atlas.index().encode().unwrap()).unwrap();

        let mut worst_screen = (0usize, "");
        let mut worst_dialog = 0usize;
        for &page in DemoPage::ALL {
            let demo = Demo::new(page);
            match page.presentation() {
                Presentation::Screen => {
                    let frame = demo.screen_frame(&decoded).unwrap();
                    worst_screen = worst_screen
                        .max((canvas_packet_bytes(&frame).unwrap(), page.metadata().key));
                }
                Presentation::NativeDialog | Presentation::LiveNativeDialog { .. } => {
                    let frame = demo.dialog(&decoded).unwrap();
                    worst_dialog = worst_dialog.max(native_dialog_packet_bytes(&frame).unwrap());
                }
                Presentation::NativeForm => {}
            }
        }

        let mut dense = Demo::new(DemoPage::Snake);
        let initial = dense.screen_frame(&decoded).unwrap();
        let snake = dense.live.snake.get_or_insert_default();
        snake.body = (0..20)
            .flat_map(|row| {
                (0..32)
                    .filter(move |col| (row + col) % 2 == 0)
                    .map(move |col| [col, row])
            })
            .collect();
        snake.food = [1, 0];
        let patch = dense.patch_from(&Demo::new(DemoPage::Snake)).unwrap();
        let patched = initial.patched(&decoded, patch).unwrap();
        worst_screen = worst_screen.max((canvas_packet_bytes(&patched).unwrap(), "dense snake"));

        let subtitle_bytes = subtitle_packet_bytes(
            Some(Rect::new(100, 100, 200, 48)),
            Some(forma::render::cursor::CursorMark::new(
                [480., 270.],
                forma::model::CursorIcon::Pointer,
                Default::default(),
            )),
            true,
        )
        .unwrap();

        assert!(
            worst_screen.0 <= 8192,
            "Screen packet for {} ({} bytes) exceeded 8192 bytes",
            worst_screen.1,
            worst_screen.0
        );
        assert!(
            subtitle_bytes <= 512,
            "Subtitle packet {subtitle_bytes} exceeded 512 bytes"
        );
        assert!(
            worst_dialog <= 32_768,
            "Dialog packet {worst_dialog} exceeded 32768 bytes"
        );
    }

    #[test]
    fn world_score_and_focus_share_the_panel_budget() {
        let fonts = demo_fonts().unwrap();
        let engine = engine(&fonts);
        let mut atlas = Atlas::default();
        art::register(&mut atlas).unwrap();
        matchday::register(&engine, &mut atlas).unwrap();
        matchday::compile(&engine, &mut atlas).unwrap();
        atlas.set_text(fonts.into_catalog()).unwrap();
        atlas.seal();
        let bytes = matchday::validate(atlas.index()).unwrap();
        assert!(bytes <= 24_576, "world and focus need {bytes} bytes");
    }

    #[test]
    fn market_and_vector_modes_fit_the_title_budget() {
        let fonts = demo_fonts().unwrap();
        let engine = engine(&fonts);
        let mut atlas = Atlas::default();
        art::register(&mut atlas).unwrap();
        for (page, parameter) in [(DemoPage::Market, 1), (DemoPage::Vectors, 0)] {
            let mut demo = Demo::new(page);
            for value in 0..demo.parameters()[usize::from(parameter)].choices.len() as u8 {
                demo.apply(Action::Set(parameter, value)).unwrap();
                let frame =
                    CanvasFrame::compile(&engine, &mut atlas, demo.screen_view().unwrap().0)
                        .unwrap();
                let bytes = frame.stream().title_nbt_bytes();
                assert!(
                    bytes <= 8192,
                    "{page:?} mode {value} title needs {bytes} bytes"
                );
            }
        }
    }
}
