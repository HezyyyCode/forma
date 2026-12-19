//! Owned nodes and rendering primitives for custom hosts.
//!
//! - Build a [`Node`] directly or embed one with [`View::from_node`](crate::model::View::from_node).
//! - Record custom paint with [`Painter`] or load vector paths with [`parse_svg`].
//! - Use an [`Engine`] and a [`GlyphIndex`] to render a [`CanvasFrame`],
//!   [`NativeDialogFrame`] or [`WorldPanelFrame`].
//! - Compare frames with [`FramePatch`] and inspect [`Damage`] before repainting.
//!
//! For application controls, start with [`crate::prelude`].
pub use crate::{PassiveNode, widgets};

// Compose a view and describe interaction.
pub use forma_model::{
    Availability, Capabilities, Control, Cursor, CursorIcon, CursorPalette, CursorSize,
    CursorStyle, Direction, FormField, FormValue, FormValues, HitBehavior, InteractionState,
    Modifiers, MouseButton, NativeForm, Node, PointerSettings, Role, Shortcut, SoundCue, Tone,
};
// Resolve layout, theme and motion.
pub use forma_model::{
    Accessibility, Affine2, Align, Appearance, Axis, Background, Bezier, Border, Boundary, Color,
    Constraints, Corners, Easing, Font, Gap, GridArea, Insets, Layer, Layout, Metrics, Motion,
    Overflow, Position, ScrollAxis, Shadow, Shape, Side, Size, Style, TextAlign, Theme, ThemeLayer,
    ThumbAxis, TrackLimit, Typography, ZLayer,
};

// Draw text, images, paths and native assets.
pub use forma_model::{
    DisplayList, Effect, Fill, FillRule, Fx, Gradient, GradientStop, ImageFallback, ImageFit,
    ImageRef, ImageSource, ImageSpec, ImageStyle, InlineAlign, InlineImage, LineCap, LineJoin,
    NativeAsset, NineSliceSource, Oscillator, Paint, Painter, Path, PathBuilder, PathCmd,
    PlayerProfile, Rect, Rgba, RichText, StaticLayerRef, Stroke, TextRun, TextSpan, VectorCommand,
    VectorGraphic, VectorPaint, ViewportFit, Wave,
};
pub use forma_vector::{parse_path_data, parse_svg};

// Compile resources and render frames.
pub use forma_assets::{
    CarrierFont, CarrierSurface, Image, Mask, NativeFonts, RunFont, VectorSupport,
};
pub use forma_model::{EngineError, Profile, RenderBudget};
pub use forma_render::{
    Anchor, Atlas, CANVAS_HEIGHT, CANVAS_WIDTH, CanvasFrame, CustomLayout, Damage, Engine,
    FramePatch, GlyphIndex, GlyphRun, GlyphStream, GlyphStyle, HudPlacement, NativeDialogFrame,
    NativeDialogSpec, PointerHit, RunContent, StampKind, WorldPanelFrame, WorldPlane, WorldPlaneId,
    motion, native_metrics,
};
