//! Build-time screen effects. Each registered chain may be enabled independently.
//!
//! Shared fragment code defines `vec4 shade(vec2 uv)`. UVs start at bottom left,
//! `logicalPosition(uv)` starts at the fitted canvas's top left. A binding named
//! `In` exposes `InSampler` and `InSize`. All draws expose `OutSize`.
#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
mod compile;
#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
mod plan;
pub mod wire;
use std::cell::RefCell;
mod filters;
#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
mod shader;

pub use filters::{Blur, ColorMatrix, Mask};
use forma_model::PostEffectId;
#[derive(Debug, PartialEq)]
struct Binding {
    name: String,
    input: Key,
    linear: bool,
}

#[derive(Debug, PartialEq)]
struct Node {
    name: String,
    code: String,
    inputs: Vec<Binding>,
    size: Option<[u16; 2]>,
    clock: bool,
    regions: Option<Mask>,
}

/// A shader invocation. Labels may repeat. Bound inputs belong to one recipe.
///
/// ```compile_fail
/// use forma_post::{Image, Pass};
/// fn escape(image: Image<'_>) -> Pass<'static> {
///     Pass::new("copy", "").linear("In", image)
/// }
/// ```
#[must_use]
pub struct Pass<'fx> {
    node: Node,
    owner: Option<&'fx Builder>,
    foreign: Option<String>,
}

impl<'fx> Pass<'fx> {
    /// Create a full viewport pass with shared fragment code.
    pub fn new(name: impl Into<String>, code: impl Into<String>) -> Self {
        let mut code = code.into();
        if code.contains('\r') {
            code = code.replace("\r\n", "\n").replace('\r', "\n");
        }
        Self {
            node: Node {
                name: name.into(),
                code,
                inputs: Vec::new(),
                size: None,
                clock: false,
                regions: None,
            },
            owner: None,
            foreign: None,
        }
    }

    fn bind(mut self, name: String, image: Image<'fx>, linear: bool) -> Self {
        if !std::ptr::eq(*self.owner.get_or_insert(image.fx), image.fx) {
            self.foreign = Some(name.clone());
        }
        self.node.inputs.push(Binding {
            name,
            input: image.key,
            linear,
        });
        self
    }
    /// Read a nearest-filtered texture.
    pub fn input(self, name: impl Into<String>, input: impl Into<Image<'fx>>) -> Self {
        self.bind(name.into(), input.into(), false)
    }
    /// Read a linearly filtered texture.
    pub fn linear(self, name: impl Into<String>, input: impl Into<Image<'fx>>) -> Self {
        self.bind(name.into(), input.into(), true)
    }
    /// Render to a fixed-size target in pixels.
    pub fn size(mut self, width: u16, height: u16) -> Self {
        self.node.size = Some([width, height]);
        self
    }

    /// Expose `Time` in seconds modulo 1200 and request clock-driven redraws.
    pub fn clock(mut self) -> Self {
        self.node.clock = true;
        self
    }

    /// Generate `regionDistance(vec2 logicalPoint)` for a union of rectangles.
    pub fn regions(mut self, mask: Mask) -> Self {
        self.node.regions = Some(mask);
        self
    }
}

#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
pub use compile::{Compiled, compile};
#[cfg(all(test, feature = "build", not(target_arch = "wasm32")))]
mod tests;

type Factory = fn(&Builder) -> Image<'_>;

/// A portable declaration. Only native pack builders retain the factory.
#[derive(Clone, Debug)]
pub struct PostEffect {
    id: PostEffectId,
    #[cfg(all(feature = "build", not(target_arch = "wasm32")))]
    definition: Definition,
}
#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
#[derive(Clone, Debug)]
enum Definition {
    Shared(Factory),
    External,
}

impl PostEffect {
    /// Define a packaged effect. The returned image is the output.
    pub const fn new(id: &'static str, _build: Factory) -> Self {
        Self {
            id: PostEffectId::new(id),
            #[cfg(all(feature = "build", not(target_arch = "wasm32")))]
            definition: Definition::Shared(_build),
        }
    }
    /// Reference a resource supplied by a separate game pack.
    pub const fn external(id: &'static str) -> Self {
        Self {
            id: PostEffectId::new(id),
            #[cfg(all(feature = "build", not(target_arch = "wasm32")))]
            definition: Definition::External,
        }
    }
    /// Pack identifier used for selection and diagnostics.
    pub fn id(&self) -> &PostEffectId {
        &self.id
    }
}
#[cfg(all(feature = "build", not(target_arch = "wasm32")))]
fn valid_size(size: [u16; 2]) -> bool {
    size.into_iter().all(|n| (1..=16384).contains(&n))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Source,
    Depth,
    Texture(usize),
    Output(usize),
    History(usize),
}

#[derive(Debug, PartialEq)]
enum Operation {
    Custom(Node),
    Blur(Key, Blur),
    Compose {
        input: Key,
        base: Key,
        matrix: Option<ColorMatrix>,
        mask: Option<Mask>,
        fraction: f32,
    },
}
#[derive(Default, PartialEq)]
struct Recipe {
    operations: Vec<Operation>,
    images: Vec<([u16; 2], Vec<u8>)>,
    history: Vec<Option<Key>>,
    error: Option<String>,
}

/// One isolated recipe. Handles cannot outlive the build callback.
pub struct Builder {
    data: RefCell<Recipe>,
}
impl Builder {
    fn fail(&self, reason: impl Into<String>) {
        self.data
            .borrow_mut()
            .error
            .get_or_insert_with(|| reason.into());
    }
    /// Color on entry to this effect.
    pub fn source(&self) -> Image<'_> {
        Image {
            fx: self,
            key: Key::Source,
        }
    }
    /// Raw reversed world depth.
    pub fn depth(&self) -> Image<'_> {
        Image {
            fx: self,
            key: Key::Depth,
        }
    }
    /// Register straight RGBA8 pixels in top-to-bottom row order.
    pub fn texture(&self, width: u16, height: u16, rgba: impl Into<Vec<u8>>) -> Image<'_> {
        let pixels = rgba.into();
        let mut data = self.data.borrow_mut();
        let key = Key::Texture(data.images.len());
        data.images.push(([width, height], pixels));
        Image { fx: self, key }
    }
    /// Allocate a read of the last completed frame, initially transparent.
    pub fn history(&self) -> History<'_> {
        let mut data = self.data.borrow_mut();
        let index = data.history.len();
        data.history.push(None);
        History { fx: self, index }
    }
    /// Commit a color image after all history reads.
    pub fn remember(&self, slot: History<'_>, image: Image<'_>) {
        if !std::ptr::eq(self, slot.fx) || !std::ptr::eq(self, image.fx) {
            self.fail("history belongs to another recipe");
            return;
        }
        let mut data = self.data.borrow_mut();
        match data.history.get_mut(slot.index) {
            Some(writer @ None) => *writer = Some(image.key),
            Some(Some(_)) => {
                data.error
                    .get_or_insert_with(|| "history already has a writer".into());
            }
            None => {
                data.error
                    .get_or_insert_with(|| "unknown history slot".into());
            }
        }
    }
    /// Add a custom step and obtain its reusable output.
    pub fn pass(&self, pass: Pass<'_>) -> Image<'_> {
        if let Some(name) = pass.foreign {
            self.fail(format!(
                "pass '{}' input '{name}' belongs to another recipe",
                pass.node.name
            ));
        } else if pass.owner.is_some_and(|owner| !std::ptr::eq(self, owner)) {
            self.fail(format!(
                "pass '{}' belongs to another recipe",
                pass.node.name
            ));
        }
        self.push(Operation::Custom(pass.node))
    }
    fn push(&self, operation: Operation) -> Image<'_> {
        let mut data = self.data.borrow_mut();
        let key = Key::Output(data.operations.len());
        data.operations.push(operation);
        Image { fx: self, key }
    }
}

/// A previous-frame sampler with a single writer.
#[derive(Clone, Copy)]
pub struct History<'a> {
    fx: &'a Builder,
    index: usize,
}
impl<'a> From<History<'a>> for Image<'a> {
    fn from(slot: History<'a>) -> Self {
        Image {
            fx: slot.fx,
            key: Key::History(slot.index),
        }
    }
}

/// A cheap, copyable reference to a recipe input or intermediate result.
#[derive(Clone, Copy)]
pub struct Image<'a> {
    fx: &'a Builder,
    key: Key,
}
impl<'a> Image<'a> {
    /// Blur this result, reusing equivalent branches.
    pub fn blur(self, blur: Blur) -> Self {
        self.fx.push(Operation::Blur(self.key, blur))
    }
    /// Transform the channels of this image.
    pub fn color(self, matrix: ColorMatrix) -> Self {
        self.compose(self.fx.source(), Some(matrix), None, 1.)
    }
    /// Preserve the entrance image outside the mask.
    pub fn mask(self, mask: Mask) -> Self {
        self.mask_over(self.fx.source(), mask)
    }
    /// Preserve a specified base outside the mask.
    pub fn mask_over(self, base: Self, mask: Mask) -> Self {
        self.compose(base, None, Some(mask), 1.)
    }
    /// Mix with the entrance image. One preserves this result.
    pub fn mix(self, fraction: f32) -> Self {
        self.mix_with(self.fx.source(), fraction)
    }
    /// Mix with an explicit base.
    pub fn mix_with(self, base: Self, fraction: f32) -> Self {
        self.compose(base, None, None, fraction)
    }
    fn compose(
        self,
        base: Self,
        matrix: Option<ColorMatrix>,
        mask: Option<Mask>,
        fraction: f32,
    ) -> Self {
        if !std::ptr::eq(self.fx, base.fx) {
            self.fx.fail("base image belongs to another recipe");
            return self;
        }
        self.fx.push(Operation::Compose {
            input: self.key,
            base: base.key,
            matrix,
            mask,
            fraction,
        })
    }
}
