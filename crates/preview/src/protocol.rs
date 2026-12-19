//! The complete workbench input protocol. Both transports accept this exact JSON.
use crate::{PreviewApp, PreviewSession};
use forma_model::{FormValues, Shortcut};
use serde::Deserialize;

/// Surface identity shared by the live and offline player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
pub(crate) enum Presentation {
    Screen,
    Hud,
    WorldPanel,
    NativeDialog,
    NativeForm,
}

/// A highlighted world control or a visual-only region. Only controls own tooltips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WorldHover {
    /// An input target ID.
    Control(usize),
    /// Index into the frame's sparse visual hints.
    Hint(usize),
}

impl WorldHover {
    pub(crate) fn control(self) -> Option<usize> {
        match self {
            Self::Control(i) => Some(i),
            Self::Hint(_) => None,
        }
    }

    pub(crate) fn marker<A>(
        self,
        frame: &forma_render::WorldPanelFrame<A>,
    ) -> Option<forma_render::WorldMarker> {
        self.resolve(frame)?.world_marker(frame.cursor_palette)
    }

    pub(crate) fn resolve<A>(
        self,
        frame: &forma_render::WorldPanelFrame<A>,
    ) -> Option<forma_render::PointerTarget<'_>> {
        match self {
            Self::Control(i) => frame.target(i).map(forma_render::PointerTarget::Control),
            Self::Hint(i) => frame
                .cursor_regions()
                .get(i)
                .map(forma_render::PointerTarget::Hint),
        }
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Request {
    Disconnect {},
    Player {
        slot: usize,
        reconnect: bool,
    },
    Open {
        index: usize,
    },
    Dispatch {
        generation: u32,
        index: usize,
    },
    Pressed {
        generation: u32,
        index: Option<usize>,
    },
    Press {
        generation: u32,
        index: usize,
        point: [i32; 2],
        shift: bool,
    },
    Secondary {
        generation: u32,
        point: [i32; 2],
        shift: bool,
    },
    Drag {
        generation: u32,
        index: usize,
        start: [i32; 2],
        end: [i32; 2],
        phase: forma_model::DragPhase,
    },
    Hover {
        generation: u32,
        point: Option<[i32; 2]>,
        scroll: [i32; 2],
    },
    Focus {
        generation: u32,
        index: usize,
    },
    Navigate {
        generation: u32,
        key: Shortcut,
    },
    Submit {
        generation: u32,
        values: FormValues,
    },
    Cancel {
        generation: u32,
    },
    Advance {
        millis: u32,
    },
    Locale {
        tag: String,
    },
    Motion {
        reduced: bool,
    },
    CarrierGrid {
        enabled: bool,
    },
    WorldAlpha {
        enabled: bool,
    },
    WorldHover {
        generation: u32,
        target: Option<WorldHover>,
    },
    Reset {},
}

impl<A: PreviewApp> PreviewSession<A> {
    /// Validate one complete request before changing a session. Results are encoded
    /// as a snapshot, a boolean for a conditional operation, or JSON null.
    ///
    /// # Errors
    ///
    /// Rejects malformed requests and propagates session errors, including stale targeted
    /// input.
    pub fn request(&mut self, json: &str) -> Result<String, String> {
        let request: Request = serde_json::from_str(json).map_err(|e| e.to_string())?;
        self.apply_request(request)
    }

    pub(crate) fn apply_request(&mut self, request: Request) -> Result<String, String> {
        match request {
            Request::Disconnect {} => self.disconnect(self.player())?,
            Request::Player { slot, reconnect } => {
                if reconnect {
                    self.reconnect(slot)?
                } else {
                    self.switch_player(slot)?
                }
            }
            Request::Open { index } => self.open(index)?,
            Request::Dispatch { generation, index } => self.dispatch(generation, index)?,
            Request::Pressed { generation, index } => {
                return Ok(self
                    .set_pressed(generation, index)?
                    .unwrap_or_else(|| "null".into()));
            }
            Request::Press {
                generation,
                index,
                point,
                shift,
            } => self.press(generation, index, point, shift)?,
            Request::Secondary {
                generation,
                point,
                shift,
            } => return Ok(self.secondary_press(generation, point, shift)?.to_string()),
            Request::Drag {
                generation,
                index,
                start,
                end,
                phase,
            } => self.drag(generation, index, start, end, phase)?,
            Request::Hover {
                generation,
                point,
                scroll,
            } => {
                let update = match (point, scroll) {
                    (point, [0, 0]) => self.hover(generation, point)?,
                    (Some(point), delta) => self.scroll(generation, point, delta)?,
                    (None, _) => None,
                };
                return Ok(update.unwrap_or_else(|| "null".into()));
            }
            Request::Focus { generation, index } => self.focus(generation, index)?,
            Request::Navigate { generation, key } => {
                return Ok(self
                    .navigate(generation, key)?
                    .unwrap_or_else(|| "null".into()));
            }
            Request::Submit { generation, values } => self.form(generation, Some(values))?,
            Request::Cancel { generation } => self.form(generation, None)?,
            Request::Advance { millis } => self.advance(millis)?,
            Request::Locale { tag } => self.set_client_locale(&tag)?,
            Request::Motion { reduced } => self.reduce_motion(reduced),
            Request::CarrierGrid { enabled } => self.set_carrier_grid(enabled),
            Request::WorldAlpha { enabled } => {
                return Ok(self.set_world_alpha_cutoff(enabled).to_string());
            }
            Request::WorldHover { generation, target } => {
                return Ok(self.set_world_hover(generation, target)?.to_string());
            }
            Request::Reset {} => self.reset(),
        }
        Ok("null".into())
    }
}
