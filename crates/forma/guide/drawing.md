# Draw text, artwork and Minecraft items

Use a widget for text or a single image. Use `canvas` when several drawing operations share one local coordinate system. Use `View::compose` when the component needs the current theme, locale or child layout. Keep input on the view that owns the drawing. [Behavior adapters](components.md#compose-custom-controls) give that view boolean, keyed selection or range semantics. Start with `ctx.node()` to pick up the effective control state and typography. A child composed with `ctx.child` inherits availability and text styling. Pass the parent’s selection explicitly if a child needs it.

## Choose the text source

| Content | How to draw it | What to prepare |
| --- | --- | --- |
| Known headings and translated labels | `text` with the program’s baked font | Register fonts for all scripts and sample each conditional branch. |
| Scores, countdowns and prices | `Font::baked_charset` | Include all possible characters, including signs, separators and units. |
| Free-form player input | `Font::Native` or `Font::Uniform` | Check client font coverage and wrapping in Minecraft. |
| Several styles on one line | `RichText` with `TextSpan` | Give each dynamic span an appropriate font. |

```rust
use forma::prelude::*;

fn wallet(name: &str, coins: u32) -> Visual<'_> {
    let line = RichText::new()
        .span(TextSpan::new(name).font(Font::Native))
        .push(" · ")
        .span(TextSpan::new(coins.to_string()).font(Font::baked_charset("0123456789")).bold())
        .colored(" coins", 0xf1c862);
    text(line)
}

let _ = wallet("Alex", 120).resolve(&Theme::dark())?;
# Ok::<(), EngineError>(())
```

A new alphabet helps with changing digits. It cannot supply a completely different image or prepare every wrapped paragraph. Test the longest label, the narrowest width and every locale. Give a custom icon a `.label(...)` describing its action. Use `.description(...)` for extra meaning, such as the cost of the purchase.

## Make an inventory cell interactive

`NativeAsset::item` looks in the items atlas. `NativeAsset::block` selects the blocks atlas. Use the sprite path including `item/` or `block/`. `avatar` reads a player profile. The standard client supplies the actual textures.

```rust
use forma::prelude::*;

#[derive(Clone)]
enum Msg { Buy, Details, OpenWallet }

let player = PlayerProfile { name: Some("Alex".into()), ..Default::default() };
let gem = NativeAsset::item("minecraft:item/diamond");
let toolbar = row([
    avatar(&player).size(28, 28), image(gem.clone()).size(24, 24),
    icon_button(image(NativeAsset::item("minecraft:item/emerald")), "Wallet")
        .on_press(Msg::OpenWallet),
]).gap(8);
let stock = item_grid(56, [item_slot(gem, 3).size(56, 56)
    .key("diamond").label("Buy three diamonds").description("Costs 12 coins")
    .on_press(Msg::Buy).on_secondary(Msg::Details)]).width(160);
let screen = column([toolbar, stock]).key("shop").resolve(&Theme::dark())?;
assert_eq!(screen.tree().children.len(), 2);
# Ok::<(), EngineError>(())
```

`item_grid` wraps slots as the available width changes. The slot draws the item and its quantity. The plugin still needs to check stock, price and permissions before transferring anything. Use the preview to verify names and hit regions, then verify heads and inventory art in Minecraft.

### Choose the image box and the artwork separately

Use the same `ImageSpec` in `image`, `Node::image`, `Painter::image`, `Background::Image` and `InlineImage::new`. The box controls layout and hit testing. The fit and anchor control where the artwork lands inside it. The default is centered `Contain`. Use `Cover` to crop, `Fill` to stretch, `ScaleDown` to prevent enlargement or `None` for intrinsic pixels. Providing one dimension lets layout infer the other from the source aspect ratio.

A live item or head measures 8 × 8 without a size. On the HUD and world panels, a 56 × 56 default slot leaves three pixels of padding on each side and centers a 40 × 40 image in the remaining space. Use `slot(content, badge)` for arbitrary views or `slot(content, None)` to omit the badge and `ItemSlotStyle` to adjust padding, content size, badge anchor and offset. For inline text use `RichText::new().image(InlineImage::new(gem).size(16, 16).gap(3))`.

Native dialogs use 8 × 8 objects on the text grid. Inspect `ctx.capabilities.native_images` when choosing a source. Select a packaged bitmap, mask or vector for a larger dialog image or a partially clipped world image. Each declaration has exactly one source.

HUD objects support rectangular sizing, rotated translucent squares up to 255 pixels per side, translucent rectangles up to 64 pixels per axis and a single clipped edge on a square up to 511 pixels per side. The pack can also store 32 size and viewport pairs for rotating rectangles and clipping multiple edges during movement. Rotation uses 64 steps per turn. Opacity uses 64 levels. A live texture cannot be sampled on the server. For arbitrary masks, multiple simultaneous effects or animated clipping, choose pack-owned artwork directly. The preview uses placeholders for live textures.

## Draw and hit-test a custom control

The following meter occupies 120 × 24 logical pixels. Drawing uses local coordinates. The border, fill and highlight are paint operations on one control, so the host exposes one hit target.

```rust
use forma::prelude::*;
use forma::drawing::DisplayList;

fn meter(percent: u8) -> View<'static, &'static str> {
    let outline = DisplayList::record(|p| p.border(Rect::new(0, 0, 120, 24), 1, 0x83edcc));
    let filled = 116 * i32::from(percent.min(100)) / 100;
    canvas(move |p| {
        p.rounded(Rect::new(0, 0, 120, 24), 5, 0x172633);
        p.clip(Rect::new(2, 2, filled, 20), |p| {
            p.gradient(Rect::new(2, 2, 116, 20), 0x17675b, 0x56dbab, 8);
        });
        p.replay(&outline);
    })
    .size(120, 24).hit_shape(Shape::rounded(5))
    .label(format!("Energy {percent}%")).on_press("details")
}

let view = meter(75).resolve(&Theme::dark())?;
assert!(view.tree().action.is_some());
# Ok::<(), EngineError>(())
```

A draw call does not reserve space. Set a size even if every command has explicit bounds. `clip` constrains drawing. `hit_shape` constrains input. For a meter that must vary at runtime, prefer `progress_bar` or `value_paint` for a continuous fill. For a few distinct painted states, sample each needed geometry during pack preparation. Move reusable `DisplayList` creation outside the view if the artwork is expensive.

## Draw a route with fallible operations

`canvas` accepts an infallible drawing closure. For operations such as `line` that can fail when the mask is too large, return the result of `Node::try_draw` from `View::compose`. The example paints a route on one panel. Later commands cover earlier ones, so the endpoint markers sit on top of the line.

```rust
use forma::prelude::*;

fn route() -> Visual<'static> {
    View::compose(|ctx| {
        let ink = ctx.theme.color(Color::Accent);
        ctx.node().size(160, 72).try_draw(|p| {
            p.rounded_rect(Rect::new(0, 0, 160, 72), Corners::new(8, 8, 2, 2), 0x172633);
            p.fill_rgba(Rect::new(0, 48, 160, 22), Rgba::rgba(0, 120));
            p.line([16, 36], [140, 12], 2, ink)?;
            p.circle([16.0, 36.0], 4.0, 0xffffff);
            p.circle([140.0, 12.0], 4.0, ink);
            p.rich_text(Rect::new(8, 49, 144, 20),
                RichText::new().colored("Route A", 0xffffff), ctx.typography());
            Ok(())
        })
    })
}

let map = route().resolve(&Theme::dark())?;
assert_eq!(map.tree().style.width, Size::Px(160));
assert!(map.tree().action.is_none());
# Ok::<(), EngineError>(())
```

`fill_rgba` takes an explicit alpha value. `rounded_rect` takes radii in clockwise order from the top left. Use `p.mask` for a single alpha bitmap or register a reusable mask with `Workbench::sprite` and pass its `SpriteRef` to `p.image`. Both masks and bitmaps support `PixelImage::new(source).tiled()` and `PixelImage::new(source).nine_slice(border)`.

## Draw a packaged image or vector

`ImageRef` identifies a bitmap by name and logical dimensions. Register matching pixels with the workbench or atlas before rendering. `image` displays the reference directly. Use `p.image(bounds, ImageSpec::new(source).fit(ImageFit::Cover))` for precise placement.

Choose a storage policy with `PixelRegistration::new(source).strategy(strategy)` at registration on the atlas or workbench. `PixelStrategy::Precompile` stores recipes for declared sizes, crops and clips. `PrecompileAndRetain` also retains source pixels for unseen geometry. `Runtime` samples the registered pixels directly. Runtime sampling increases index size and quantizes coverage.

Unsupported native geometry returns an error by default. `UnsupportedPolicy::Hide` preserves layout and hit targets while omitting the artwork. `IgnoreEffects` permits dropping decorative effects only. Invalid resources always produce errors.

```rust
use forma::prelude::*;
use forma::drawing::{ImageRef, parse_svg};
use std::sync::Arc;

const FLAG: ImageRef = ImageRef::new("team:flag", 16, 8);
let mark = Arc::new(parse_svg(
    r##"<svg viewBox="0 0 16 16"><path fill="#42c9a7" d="M1 8L7 14L15 2Z"/></svg>"##
)?);
let art = canvas(move |p| {
    p.image(Rect::new(0, 0, 32, 32), FLAG);
    p.translate(36, 0, |p| p.image(Rect::new(0, 0, 32, 32), mark));
}).size(68, 32);
let row = row([image::<()>(FLAG), art]).gap(8);
let _ = row.resolve(&Theme::dark())?;
# Ok::<(), EngineError>(())
```

This checks the view declaration. Rendering also needs the bitmap named `team:flag`. `Contain` preserves the whole image, `Cover` crops to fill, `Fill` stretches and `None` keeps the original size. Decode PNG bytes with `Image::from_png`. Use `PixelRegistration::new(image).dense()` for a bitmap at three times the logical dimensions on both axes. Create a grid with `PixelSheet::new(source, cols, rows)`. Select `sheet.frame(index)?` for a zero-based static cell or `sheet.play(fps)?` for cyclic playback at a positive rate. Each cell must occupy a whole number of source pixels. A crop is relative to the selected cell. Tiling and nine-slice borders apply to the crop. Leave at least one source pixel in the center on each axis. When a destination is smaller than the combined borders, the borders shrink proportionally and the center disappears on that axis. Tiled and nine-slice images default to `Fill`. Override placement with `ImageSpec::new(pixels).fit(...)`.

The default transaction budget allows 4,096 additional animation frame recipes. Use `Atlas::set_image_frame_budget` or `Workbench::image_frame_budget` to adjust it. Choose runtime sampling explicitly for large animations. Static layers accept fixed cells only. Snapshot dialogs select the opening frame. A redraw patch draws the current sample once. Keep cyclic playback in the view tree. Runtime sampling supports new geometry on prepared materials and editable layers, including initially empty ones.

Parse complex SVGs once when preparing resources. Share the `Arc` and clone the handle for each view. For procedural paths use `fill_path` and `stroke_path`. Painter transforms use the top left of the supplied bounds as the local origin. A path mask clips the entire group. `p.opacity` multiplies alpha after overlapping draws have been blended. These scopes affect drawing only. On a dynamic node, `FramePatch::redraw` replaces the full list including its group hierarchy. An empty list clears it. Use `FramePatch` for changes to the containing layer’s pose. Apply a view transform when paint and input need to move together.
