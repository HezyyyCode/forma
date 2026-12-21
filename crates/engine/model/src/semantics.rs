use serde::{Deserialize, Serialize};

/// Semantic purpose of a node, independent of its visual styling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// Content without a more specific role.
    #[default]
    Generic,
    /// Container grouping related controls.
    Panel,
    /// Readable text.
    Label,
    /// Illustration or icon.
    Image,
    /// Control that triggers an action.
    Button,
    /// Button or custom control with persistent on/off state.
    Toggle,
    /// Switch exposing its on/off state through [`Control::checked`].
    Switch,
    /// Checkbox exposing its mark through [`Control::checked`].
    Checkbox,
    /// One selectable page label.
    Tab,
    /// An editable value.
    Field,
    /// Interactive track controlling a viewport.
    ScrollBar,
    /// Interactive track for selecting a numeric value.
    Slider,
    /// Indicator of task completion.
    Progress,
    /// Collection of related entries.
    List,
    /// One entry in a list.
    ListItem,
    /// Collection of available actions.
    Menu,
    /// A command or choice within a menu.
    MenuItem,
    /// Data arranged in rows and columns.
    Table,
    /// Hierarchical collection of expandable entries.
    Tree,
    /// Control that chooses an option.
    Select,
    /// Container divided into adjacent panes.
    SplitPane,
    /// One mutually exclusive option.
    Radio,
    /// Group of mutually exclusive options.
    RadioGroup,
    /// Group of tabs selecting a page.
    TabList,
    /// Foreground scope that restricts interaction to its contents.
    Modal,
    /// Message calling attention to a change.
    Alert,
}

/// Whether a control is available for interaction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Availability {
    /// Accept input normally.
    #[default]
    Ready,
    /// Prevent input until explicitly enabled.
    Disabled,
    /// Prevent input while work is pending.
    Loading,
}

impl Availability {
    /// Choose between ready and disabled from an application condition.
    #[must_use]
    pub const fn from_enabled(enabled: bool) -> Self {
        if enabled { Self::Ready } else { Self::Disabled }
    }
}

/// Semantic color intent interpreted by the theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tone {
    /// Default emphasis.
    #[default]
    Neutral,
    /// Destructive action or error.
    Danger,
    /// Condition requiring attention.
    Warning,
    /// Successful outcome.
    Success,
}

/// Transient input state used to style a control.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InteractionState {
    /// The pointer is over the control.
    pub hovered: bool,
    /// The control owns keyboard focus.
    pub focused: bool,
    /// An activation is being held.
    pub pressed: bool,
}

/// Model-derived semantics used for styling and input eligibility.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Control {
    /// Whether the control currently accepts input.
    pub availability: Availability,
    /// Whether this entry belongs to the selection.
    pub selected: bool,
    /// Current boolean state of a checkable control.
    pub checked: bool,
    /// Whether the associated content is open.
    pub expanded: bool,
    /// Semantic emphasis requested from the theme.
    pub tone: Tone,
}
impl Control {
    /// Return whether the control is [`Availability::Ready`].
    pub fn interactive(self) -> bool {
        self.availability == Availability::Ready
    }
}

/// Numeric state for hosts that expose range controls to assistive technology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RangeValue {
    /// Lowest selectable value.
    pub min: u32,
    /// Highest selectable value.
    pub max: u32,
    /// Current value, including either endpoint.
    pub value: u32,
}

/// Horizontal pointer geometry of a range control, relative to its content box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RangeTrack {
    /// Distances from the leading and trailing edges to the selectable endpoints.
    Insets(u16, u16),
    /// Follow a child thumb's actual size and grab location after layout.
    Thumb {
        /// Stable path of the thumb within the control.
        key: String,
        /// Intrinsic width used when the thumb is outside the projected clip.
        width: u16,
    },
}

/// How a node participates in pointer picking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HitBehavior {
    /// Actions, tooltips and unavailable views cover targets behind them.
    #[default]
    Auto,
    /// Ignore this view during pointer picking. Children remain independent.
    PassThrough,
    /// Consume pointer hits without requiring an action.
    Block,
}

/// Semantic stacking bands ordered from back to front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ZLayer {
    /// Decoration behind ordinary content.
    Background,
    /// Default document content.
    #[default]
    Content,
    /// Floating content such as a popover.
    Floating,
    /// Content drawn above floating controls.
    Overlay,
    /// Input-restricting modal content.
    Modal,
    /// Hover hints above modal content.
    Tooltip,
    /// Notifications in the highest band.
    Notification,
}

/// Index into the [`crate::Bindings`] table for one resolved tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionId(pub usize);

/// Direction of logical focus movement or a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Direction {
    /// Toward the top of the canvas.
    Up,
    /// Toward the left edge.
    Left,
    /// Toward the bottom of the canvas.
    Down,
    /// Toward the right edge.
    Right,
}

impl Direction {
    /// Directions in binding order.
    pub const ALL: [Self; 4] = [Self::Up, Self::Left, Self::Down, Self::Right];
}

/// Keyboard participation, entry preference and grouping are orthogonal to pointer behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Focus {
    /// Whether the control participates in keyboard traversal.
    pub enabled: bool,
    /// Prefer this control when entering a focus scope.
    pub initial: bool,
    /// Monotonic focus request in the current mount.
    pub request: Option<u64>,
    /// Prefer navigation among descendants of this group.
    pub group: bool,
}
impl Default for Focus {
    fn default() -> Self {
        Self {
            enabled: true,
            initial: false,
            request: None,
            group: false,
        }
    }
}
