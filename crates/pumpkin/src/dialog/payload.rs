use super::ACTION_PREFIX;
use crate::{NativeDialogFrame, PageId, text::run_to_nbt};
use forma_render::{LINE_HEIGHT, NATIVE_DIALOG_TEXT_PADDING, RunContent, spacing};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

fn text(value: String) -> NbtCompound {
    let mut part = NbtCompound::new();
    part.put_string("text", value);
    part
}

fn move_pen(parts: &mut Vec<NbtTag>, delta: i32) {
    if delta != 0 {
        parts.push(text(spacing(delta).map(|(code, _)| code).collect()).into());
    }
}

fn menu_body<Action>(menu: &NativeDialogFrame<Action>, id: PageId, revision: u64) -> NbtCompound {
    let stream = menu.stream();
    let mut parts = Vec::with_capacity(menu.hotspots().len() * 2 + stream.runs.len() + 3);
    let rows = usize::from(menu.height().div_ceil(LINE_HEIGHT));
    let mut lines = vec![Vec::new(); rows + 1];
    let mut line = 1;
    for run in &stream.runs {
        match &run.content {
            RunContent::Text(content) => {
                for (offset, value) in content.split('\n').enumerate() {
                    if offset != 0 {
                        line += 1;
                    }
                    if !value.is_empty() {
                        lines[line].push(run_to_nbt(run, Some(value)));
                    }
                }
            }
            RunContent::AtlasSprite { .. } | RunContent::PlayerHead { .. } => {
                lines[line].push(run_to_nbt(run, None));
            }
        }
    }
    let mut hits = menu.hotspots().iter().peekable();
    for (row, content) in lines.into_iter().enumerate() {
        if row != 0 {
            parts.push(text("\n".into()).into());
        }
        let mut pen = 0;
        while let Some(hit) = hits.next_if(|hit| usize::from(hit.row) == row) {
            move_pen(&mut parts, hit.bounds.left - pen);
            let mut event = NbtCompound::new();
            event.put("action", "custom");
            let action = match menu.exit() {
                Some(exit) if exit == hit.target => format!("{ACTION_PREFIX}{}/exit", id.0),
                Some(_) => format!("{}/r{revision}", id.dialog_action(hit.target.0)),
                None => id.dialog_action(hit.target.0),
            };
            event.put_string("id", action);
            let mut part = text(hit.glyph.to_string());
            part.put_compound("click_event", event);
            parts.push(part.into());
            pen = hit.bounds.right();
        }
        if content.is_empty() {
            if row == 0 || pen != 0 {
                move_pen(&mut parts, stream.advance - pen);
            } else if row == rows {
                move_pen(&mut parts, stream.peak);
            }
        } else {
            move_pen(&mut parts, -pen);
            parts.extend(content.into_iter().map(NbtTag::from));
        }
    }
    let mut contents = text(String::new());
    contents.put("font", "forma:ui");
    contents.put_int("shadow_color", 0);
    contents.put_bool("bold", false);
    contents.put_bool("italic", false);
    contents.put_list("extra", parts);
    let mut body = NbtCompound::new();
    body.put("type", "minecraft:plain_message");
    body.put_int(
        "width",
        stream.peak + 2 * i32::from(NATIVE_DIALOG_TEXT_PADDING),
    );
    body.put_compound("contents", contents);
    body
}

pub(super) fn header(width: u16) -> NbtCompound {
    const INSET: u16 = 24;
    const WARNING_WIDTH: u16 = 20;
    const TITLE_GAP: u16 = 10;
    let advance = width.saturating_sub(2 * INSET + WARNING_WIDTH + TITLE_GAP);
    let mut title = text(spacing(i32::from(advance)).map(|(code, _)| code).collect());
    title.put("font", "forma:ui");
    title
}

pub(crate) fn dialog_list<Action>(menu: &NativeDialogFrame<Action>, id: PageId) -> NbtCompound {
    revision_list(menu, id, 0)
}

pub(crate) fn revision_list<Action>(
    menu: &NativeDialogFrame<Action>,
    id: PageId,
    revision: u64,
) -> NbtCompound {
    let mut dialog = NbtCompound::new();
    dialog.put("type", "minecraft:dialog_list");
    dialog.put_compound("title", header(menu.width()));
    dialog.put_list("dialogs", Vec::new());
    dialog.put_bool("pause", false);
    dialog.put_bool("can_close_with_escape", menu.exit().is_none());
    dialog.put("after_action", "none");
    dialog.put_list("body", vec![menu_body(menu, id, revision).into()]);
    dialog
}
