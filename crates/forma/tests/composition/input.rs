use forma::drawing::*;

#[test]
fn hit_policy_is_independent_of_the_visual_role() {
    for role in [Role::Generic, Role::Panel, Role::Button, Role::Image] {
        for (policy, expected) in [
            (HitBehavior::Auto, None),
            (HitBehavior::Block, None),
            (HitBehavior::PassThrough, Some(&"under")),
        ] {
            let tree = Node::stack("root")
                .child(Node::new("under").size(80, 40).on_click("under"))
                .child(
                    Node::new("over")
                        .size(60, 30)
                        .role(role)
                        .enabled(false)
                        .hit(policy),
                );
            let frame =
                CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), tree).unwrap();
            assert_eq!(frame.at(10., 10.).and_then(|id| frame.action(id)), expected);
            assert_eq!(frame.action(frame.at(70., 10.).unwrap()), Some(&"under"));
        }
    }
}

#[test]
fn visibility_keeps_space_and_resources_while_gating_the_entire_subtree() {
    let page = |visible| {
        Node::column("page")
            .child(
                Node::stack("section")
                    .size(120, 32)
                    .opacity(200)
                    .visible(visible)
                    .child(
                        Node::new("inner")
                            .size(64, 24)
                            .rounded(5)
                            .bg_rgb(0x319060)
                            .on_click(1),
                    ),
            )
            .child(Node::new("next").size(120, 32).on_click(2))
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let hidden = CanvasFrame::compile(&engine, &mut atlas, page(false)).unwrap();
    atlas.seal();
    assert!(hidden.at(12., 12.).is_none());
    assert_eq!(hidden.action(hidden.at(12., 44.).unwrap()), Some(&2));
    let shown = hidden
        .reconcile(&engine, atlas.index(), page(true))
        .unwrap();
    assert_eq!(shown.action(shown.at(12., 12.).unwrap()), Some(&1));
    assert_eq!(shown.action(shown.at(12., 44.).unwrap()), Some(&2));
    let fresh = CanvasFrame::render(&engine, atlas.index(), page(true)).unwrap();
    assert_eq!(shown.stream(), fresh.stream());
}

#[test]
fn disabled_parent_gates_all_child_bindings_and_keeps_their_semantics() {
    let child = forma::widgets::checkbox("Sync", true, |_| 10)
        .key("sync")
        .on_secondary(20)
        .on_shortcut(Direction::Right, 30)
        .description("Synchronize scores");
    let tree = forma::widgets::column([child])
        .key("panel")
        .enabled(false)
        .resolve(&Theme::default())
        .unwrap();
    let frame = CanvasFrame::compile(
        &Engine::new(&crate::support::fonts()),
        &mut Atlas::default(),
        tree,
    )
    .unwrap();

    assert!(frame.targets().is_empty());
    assert_eq!(frame.resolve_shortcut(None, Direction::Right), None);
    let sync = frame
        .semantics
        .iter()
        .find(|node| node.key == "panel/sync")
        .unwrap();
    assert!(sync.state.checked);
    assert_eq!(sync.state.availability, Availability::Disabled);
    assert_eq!(sync.description.as_deref(), Some("Synchronize scores"));
    assert_eq!(sync.target, None);
}

#[test]
fn world_primary_dispatch_never_activates_a_secondary_only_or_disabled_action() {
    let root = Node::stack("page")
        .child(
            Node::new("disabled")
                .size(20, 20)
                .on_click("disabled")
                .enabled(false),
        )
        .child(
            Node::new("menu")
                .at(30, 0)
                .size(20, 20)
                .on_secondary("more")
                .layer(Layer {
                    transform: Affine2::scale(2., 2.).unwrap(),
                    ..Layer::default()
                }),
        );
    let frame = WorldPanelFrame::compile(
        &Engine::default(),
        &mut Atlas::default(),
        Profile::new(100, 50),
        root,
    )
    .unwrap();

    assert_eq!(frame.action(0), None);
    let hit = frame.target_at(40.5, 10.5).unwrap();
    assert_eq!(frame.action(hit.id.0), None);
    assert_eq!(
        frame.action_for(hit.id.0, MouseButton::Secondary),
        Some(&"more")
    );
    assert_eq!(frame.local(hit.id.0, 40, 10), Some([10, 10]));
}

#[test]
fn secondary_only_controls_can_take_focus_and_route_directions_without_a_primary_action() {
    let panel = Node::stack("page").on_page_direction(|_| "page").child(
        Node::new("menu")
            .size(32, 24)
            .dynamic()
            .on_secondary("more")
            .on_direction(|_| "navigate"),
    );
    let mut atlas = Atlas::default();
    let frame = CanvasFrame::compile(&Engine::default(), &mut atlas, panel).unwrap();
    let id = frame.traverse(None, false).unwrap();
    let hit = frame.target_at(5., 5.).unwrap();
    assert_eq!(frame.target(id), Some(hit));
    assert_eq!(frame.action_for(id, MouseButton::Primary), None);
    assert_eq!(frame.action_for(id, MouseButton::Secondary), Some(&"more"));
    assert_eq!(
        frame.resolve_shortcut(Some(id), Direction::Down),
        Some(&"navigate")
    );
    assert_eq!(frame.resolve_shortcut(None, Direction::Down), Some(&"page"));

    let hidden = frame
        .patched(atlas.index(), FramePatch::default().visible("menu", false))
        .unwrap();
    assert_eq!(hidden.target(id), None);
    assert_eq!(hidden.action_for(id, MouseButton::Secondary), None);
    assert_eq!(hidden.resolve_shortcut(Some(id), Direction::Down), None);
}

#[test]
fn fallible_mapping_validates_nested_direction_bindings_and_stops_at_the_first_error() {
    let item = Node::new("compact").on_click(1).at_width(
        80,
        Node::new("wide")
            .on_secondary(2)
            .on_direction(|dir| if dir == Direction::Left { -1 } else { 3 }),
    );
    let mut seen = Vec::new();
    let result = item.try_map_actions(|action| {
        seen.push(action);
        u8::try_from(action)
    });
    assert!(result.is_err());
    assert_eq!(seen, [1, 2, 3, -1]);
}

#[test]
fn malformed_tooltip_bindings_never_become_dispatchable_actions() {
    let mut control = Node::text("owner", "Open").on_click("open");
    control.tooltip = Some(Box::new(Node::text("hint", "Invalid").on_click(())));
    let result = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), control);
    assert!(matches!(result, Err(EngineError::Unsupported {
        feature: "activation", surface: "tooltip", node,
    }) if node == "hint"));
}

#[test]
fn tooltip_capabilities_apply_during_composition_and_to_inactive_branches() {
    use forma::model::{View, Visual};
    let tip = Visual::compose(|ctx| {
        assert_eq!(ctx.capabilities, Capabilities::TOOLTIP);
        Ok(ctx.node())
    })
    .optional_tooltip(Visual::from_node(Node::text("nested", "Optional")));
    let composed = View::<()>::from_node(Node::new("owner"))
        .tooltip(tip)
        .resolve(&Theme::default())
        .unwrap();
    assert!(composed.tree().tooltip.as_ref().unwrap().tooltip.is_none());

    let world = View::<()>::from_node(Node::new("world-owner"))
        .tooltip(Visual::compose(|ctx| {
            assert!(!ctx.capabilities.local_effects);
            assert!(!ctx.capabilities.scroll);
            Ok(ctx.node())
        }))
        .resolve_for(
            &Theme::default(),
            &Default::default(),
            Capabilities::WORLD_PANEL,
        )
        .unwrap();
    assert!(world.tree().tooltip.is_some());

    let bad = Node::<()>::new("owner").tooltip(Node::text("help", "A hint").at_width(
        500,
        Node::new("wide").child(Node::new("inactive").role(Role::Modal)),
    ));
    assert!(
        matches!(Capabilities::SCREEN.validate(&bad), Err(EngineError::Unsupported {
        feature: "input blocking", surface: "tooltip", node,
    }) if node == "inactive")
    );
}

#[test]
fn pointer_picking_uses_the_same_subpixel_position_and_binding_on_both_surfaces() {
    // Half-size pixels let two positions in the same surface pixel select different
    // local pixels. The control starts at (15, 15) after scaling about its center.
    let tree = || {
        Node::stack("page").child(
            Node::stack("container")
                .at(10, 10)
                .size(20, 20)
                .layer(Layer {
                    transform: Affine2::scale(0.5, 0.5).unwrap(),
                    ..Layer::default()
                })
                .child(
                    Node::new("field")
                        .size(20, 20)
                        .on_click("draw")
                        .on_secondary("erase"),
                ),
        )
    };
    let engine = Engine::default();
    let hud = CanvasFrame::compile(&engine, &mut Atlas::default(), tree()).unwrap();
    let world =
        WorldPanelFrame::compile(&engine, &mut Atlas::default(), Profile::new(60, 60), tree())
            .unwrap();
    for (x, expected) in [(16.25, [2, 4]), (16.75, [3, 4])] {
        for (button, message) in [
            (MouseButton::Primary, "draw"),
            (MouseButton::Secondary, "erase"),
        ] {
            for hit in [
                hud.pick_for(x, 17.25, button),
                world.pick_for(x, 17.25, button),
            ] {
                let hit = hit.unwrap();
                assert_eq!(hit.target.area.key, "field");
                assert_eq!(*hit.action, message);
                assert_eq!(hit.local, expected);
            }
        }
    }
    assert_eq!(hud.pick(16.25, 17.25), Some((&"draw", [2, 4])));
    assert_eq!(world.pick(16.25, 17.25), hud.pick(16.25, 17.25));
}

#[test]
fn a_frontmost_secondary_only_control_does_not_forward_primary_clicks() {
    let tree = || {
        Node::stack("page")
            .child(Node::new("behind").size(60, 60).on_click("behind"))
            .child(Node::new("menu").size(30, 30).on_secondary("options"))
    };
    let engine = Engine::default();
    let hud = CanvasFrame::compile(&engine, &mut Atlas::default(), tree()).unwrap();
    let world =
        WorldPanelFrame::compile(&engine, &mut Atlas::default(), Profile::new(60, 60), tree())
            .unwrap();
    assert!(hud.pick(8., 8.).is_none());
    assert!(world.pick(8., 8.).is_none());
    for hit in [
        hud.pick_for(8., 8., MouseButton::Secondary),
        world.pick_for(8., 8., MouseButton::Secondary),
    ] {
        let hit = hit.unwrap();
        assert_eq!(*hit.action, "options");
        assert_eq!(hit.local, [8, 8]);
    }
    assert_eq!(hud.pick(48., 8.), Some((&"behind", [48, 8])));
    assert_eq!(world.pick(48., 8.), hud.pick(48., 8.));
}

#[test]
fn direction_keys_resolve_per_key_from_focus_to_ancestors_then_page() {
    use Direction::*;
    let page = |value| {
        Node::column("page")
            .on_shortcut(Left, "parent")
            .on_page_shortcut(Left, "page-left")
            .on_page_shortcut(Up, "page-up")
            .child(
                Node::new("volume")
                    .size(40, 20)
                    .on_click("mute")
                    .on_shortcut(Right, value)
                    .on_page_shortcut(Right, "page-right"),
            )
            .child(Node::new("save").size(40, 20).on_click("save"))
            .map_actions(String::from)
    };
    let engine = Engine::default();
    let mut atlas = Atlas::default();
    let first = CanvasFrame::compile(&engine, &mut atlas, page("increase")).unwrap();
    atlas.seal();
    let updated = first
        .reconcile(&engine, atlas.index(), page("raise"))
        .unwrap();
    for (frame, value) in [(&first, "increase"), (&updated, "raise")] {
        let volume = frame.traverse(None, false);
        let save = frame.traverse(volume, false);
        let action = |focus, key| frame.resolve_shortcut(focus, key).map(String::as_str);
        assert_eq!(action(volume, Right), Some(value));
        assert_eq!(action(volume, Left), Some("parent"));
        assert_eq!(action(volume, Up), Some("page-up"));
        assert_eq!(action(volume, Down), None);
        assert_eq!(frame.neighbor(volume, Down), save);
        assert_eq!(action(save, Right), Some("page-right"));
        assert_eq!(action(None, Left), Some("page-left"));
        assert_eq!(action(None, Right), Some("page-right"));
        assert_eq!(action(Some(usize::MAX), Up), None);
    }
}

#[test]
fn modal_and_disabled_branches_isolate_both_direction_scopes() {
    use Direction::*;
    let tree = Node::stack("page")
        .on_direction(|_| "outside")
        .on_page_direction(|_| "outside-page")
        .child(
            Node::column("modal")
                .role(Role::Modal)
                .on_page_shortcut(Up, "inside-page")
                .child(Node::new("close").size(40, 20).on_click("close"))
                .child(
                    Node::new("disabled")
                        .enabled(false)
                        .on_page_shortcut(Down, "disabled")
                        .on_shortcut(Right, "disabled")
                        .on_click("disabled"),
                ),
        );
    let frame = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), tree).unwrap();
    let focus = frame.traverse(None, false).unwrap();
    assert_eq!(frame.action(focus), Some(&"close"));
    for target in [Some(focus), None] {
        assert_eq!(frame.resolve_shortcut(target, Up), Some(&"inside-page"));
        assert_eq!(frame.resolve_shortcut(target, Down), None);
        assert_eq!(frame.resolve_shortcut(target, Right), None);
    }
}

#[test]
fn changing_one_direction_preserves_other_keys_and_the_other_scope() {
    use Direction::*;
    let tree = Node::new("tool")
        .size(40, 20)
        .on_click(0)
        .on_page_direction(|_| 1)
        .on_direction(|_| 2)
        .on_page_shortcut(Up, 3)
        .on_shortcut(Left, 4);
    let frame = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), tree).unwrap();
    let focus = frame.traverse(None, false);
    assert_eq!(frame.resolve_shortcut(focus, Left), Some(&4));
    assert_eq!(frame.resolve_shortcut(focus, Up), Some(&2));
    assert_eq!(frame.resolve_shortcut(None, Up), Some(&3));
    assert_eq!(frame.resolve_shortcut(None, Left), Some(&1));
}

#[test]
fn targets_are_distinct_even_when_a_projection_reuses_an_action() {
    use forma::model::ActionId;
    let tree = Node::row("tools")
        .child(Node::new("a").size(20, 20).on_click(ActionId(7)))
        .child(Node::new("b").size(20, 20).on_secondary(ActionId(7)))
        .child(
            Node::new("hint")
                .size(20, 20)
                .tooltip(Node::text("help", "Hint")),
        );
    let page = Engine::default()
        .project(&tree, Profile::new(60, 20))
        .unwrap();
    let a = page.target_at(1., 1.).unwrap();
    let b = page.target_at(21., 1.).unwrap();
    let hint = page.target_at(41., 1.).unwrap();
    assert_ne!(a.id, b.id);
    assert_ne!(b.id, hint.id);
    assert!(!hint.is_actionable());
    assert_eq!(page.pick(1., 1.), Some(ActionId(7)));
    assert_eq!(page.pick(21., 1.), None);
    assert_eq!(
        page.pick_for(21., 1., MouseButton::Secondary),
        Some(ActionId(7))
    );
}

#[test]
fn batch_directions_preserve_modified_keys_in_both_scopes() {
    use forma::model::Shortcut;
    let node = Node::new("menu")
        .size(40, 20)
        .on_click(0)
        .on_shortcut(Shortcut::ShiftRight, 1)
        .on_page_shortcut(Shortcut::ShiftUp, 2)
        .on_direction(|_| 3)
        .on_page_direction(|_| 4);
    let hud = CanvasFrame::compile(&Engine::default(), &mut Atlas::default(), node).unwrap();
    let focus = hud.initial_focus();
    assert_eq!(
        hud.resolve_shortcut(focus, Shortcut::ShiftRight).unwrap(),
        &1
    );
    assert_eq!(hud.resolve_shortcut(None, Shortcut::ShiftUp).unwrap(), &2);
    assert_eq!(hud.resolve_shortcut(focus, Direction::Right), Some(&3));
    assert_eq!(hud.resolve_shortcut(None, Direction::Up), Some(&4));
}

#[test]
fn fixed_messages_can_be_inspected_without_evaluating_input_factories() {
    use forma::prelude::{Theme, button};
    let constant = button("Go")
        .on_press(7)
        .on_secondary(9)
        .resolve(&Theme::default())
        .unwrap();
    let tree = constant.tree();
    assert_eq!(
        constant
            .bindings()
            .get(tree.action.unwrap())
            .unwrap()
            .fixed(),
        Some(&7)
    );
    assert_eq!(
        constant
            .bindings()
            .get(tree.secondary_action.unwrap())
            .unwrap()
            .fixed(),
        Some(&9)
    );
    let dynamic = button::<u8>("Go")
        .on_input(|_| panic!("inspecting the binding must be inert"))
        .resolve(&Theme::default())
        .unwrap();
    assert!(
        dynamic
            .bindings()
            .get(dynamic.tree().action.unwrap())
            .unwrap()
            .fixed()
            .is_none()
    );
}
