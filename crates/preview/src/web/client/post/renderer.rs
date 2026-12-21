use super::gpu::{Gl, Gpu, Program, Target};
use crate::post::{Input, Resources};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use std::{collections::BTreeMap, rc::Rc};
use web_sys::{HtmlCanvasElement, WebGlUniformLocation};

type Size = [u32; 2];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Backdrop {
    Gradient,
    Checker,
    Depth,
}

#[derive(PartialEq, Clone)]
pub(super) struct SceneSettings {
    pub size: Size,
    pub mode: Backdrop,
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    pub cell: f32,
    pub connection: u64,
    pub reduced: bool,
}

struct Background {
    program: Program,
    depth: Option<WebGlUniformLocation>,
    color: Option<Rc<Target>>,
    z: Option<Rc<Target>>,
    dirty: bool,
    moving: bool,
}

impl Background {
    fn new(gpu: &Gpu, settings: &SceneSettings) -> Result<Self, String> {
        let program = Program::compile(
            &gpu.gl,
            crate::post::TRIANGLE,
            include_str!("scene.fsh"),
            std::iter::empty(),
        )?;
        let depth = program.uniform("DepthOnly");
        let mut background = Self {
            program,
            depth,
            color: None,
            z: None,
            dirty: true,
            moving: settings.mode == Backdrop::Depth && !settings.reduced,
        };
        background.configure(gpu, settings);
        Ok(background)
    }

    fn configure(&mut self, gpu: &Gpu, settings: &SceneSettings) {
        self.dirty = true;
        self.moving = settings.mode == Backdrop::Depth && !settings.reduced;
        let program = &self.program;
        program.begin(settings.size, 0.);
        gpu.gl
            .uniform1i(program.uniform("Mode").as_ref(), settings.mode as i32);
        gpu.gl
            .uniform1f(program.uniform("Cell").as_ref(), settings.cell);
        for (name, [r, g, b]) in [("Top", settings.top), ("Bottom", settings.bottom)] {
            gpu.gl.uniform3f(program.uniform(name).as_ref(), r, g, b);
        }
    }

    fn paint(&self, gpu: &Gpu, size: Size, time: f32, depth: bool, target: Option<&Target>) {
        self.program
            .begin(size, if self.moving { time } else { 0. });
        gpu.gl.uniform1i(self.depth.as_ref(), i32::from(depth));
        gpu.output(target, size);
        gpu.gl.draw_arrays(Gl::TRIANGLES, 0, 3);
    }
}

enum Read {
    Scene,
    Depth,
    Image(Rc<Target>),
    Result(usize),
    History(usize),
}

struct Draw {
    key: (String, usize),
    program: Rc<Program>,
    inputs: Vec<(Read, bool)>,
    size: Size,
    dynamic: bool,
    ready: bool,
    cache: bool,
    release: Vec<usize>,
    output: Option<Rc<Target>>,
    history: Option<Rc<Target>>,
}

pub(super) struct Renderer {
    gpu: Gpu,
    background: Background,
    pub settings: SceneSettings,
    pub ids: Vec<String>,
    draws: Vec<Draw>,
    programs: BTreeMap<usize, Rc<Program>>,
    images: BTreeMap<String, Rc<Target>>,
    blit: Program,
    dynamic: bool,
}

impl Renderer {
    pub fn new(canvas: &HtmlCanvasElement, settings: SceneSettings) -> Result<Self, String> {
        let gpu = Gpu::new(canvas)?;
        let background = Background::new(&gpu, &settings)?;
        let blit = Program::compile(
            &gpu.gl,
            crate::post::TRIANGLE,
            "#version 300 es
precision highp float;
in vec2 texCoord;
out vec4 fragColor;
uniform sampler2D InSampler;
void main() { fragColor = vec4(texture(InSampler, texCoord).rgb, 1.0); }",
            std::iter::once("In"),
        )?;
        Ok(Self {
            gpu,
            background,
            settings,
            ids: Vec::new(),
            draws: Vec::new(),
            programs: BTreeMap::new(),
            images: BTreeMap::new(),
            blit,
            dynamic: false,
        })
    }

    // Scene changes invalidate pixels, never the linked programs or static assets.
    pub fn reset_scene(&mut self, settings: SceneSettings) {
        if self.settings.size != settings.size {
            self.background.color = None;
        }
        if self.settings.mode != settings.mode || self.settings.size != settings.size {
            self.background.z = None;
        }
        self.background.configure(&self.gpu, &settings);
        if self.settings.connection != settings.connection {
            self.draws.clear();
        }
        self.settings = settings;
        self.ids.clear();
    }

    pub fn dynamic(&self) -> bool {
        if self.draws.is_empty() {
            self.background.moving
        } else {
            self.dynamic
        }
    }

    fn image(&mut self, library: &Resources, key: &str) -> Result<Rc<Target>, String> {
        if let Some(t) = self.images.get(key) {
            return Ok(Rc::clone(t));
        }
        let image = library.textures.get(key).ok_or("missing post texture")?;
        let pixels = BASE64_STANDARD
            .decode(&image.rgba)
            .map_err(|e| e.to_string())?;
        let [w, h] = image.size;
        if !image.size.into_iter().all(|n| (1..=16384).contains(&n))
            || pixels.len() != usize::from(w) * usize::from(h) * 4
        {
            return Err("post texture size mismatch".into());
        }
        self.gpu.check_size(image.size.map(u32::from))?;
        let target = Rc::new(Target::new(
            &self.gpu.gl,
            image.size.map(u32::from),
            Some(&pixels),
        )?);
        self.images.insert(key.into(), Rc::clone(&target));
        Ok(target)
    }

    pub fn idle(&mut self) {
        self.draws.clear();
        self.ids.clear();
        self.images.clear();
        self.background.color = None;
        self.background.z = None;
        self.gpu.begin_plan();
        self.gpu.trim();
    }

    // Materialize the plan, preserving compatible history independently of
    // whether a static output can be reused from the unchanged stack prefix.
    pub fn configure(&mut self, ids: &[String], library: &Resources) -> Result<(), String> {
        let plan = crate::web::post_plan::Plan::build(ids, library, self.background.moving)?;
        let prefix = self.ids.iter().zip(ids).take_while(|(a, b)| a == b).count();
        let mut previous = std::mem::take(&mut self.draws)
            .into_iter()
            .map(|d| (d.key.clone(), d))
            .collect::<BTreeMap<_, _>>();
        self.dynamic = false;
        let mut history = Vec::new();
        self.draws.reserve(plan.steps.len());
        for step in plan.steps {
            let id = &ids[step.order];
            let pass = &library.effects[id][step.index];
            if pass.inputs.len() > self.gpu.max_inputs {
                return Err(format!(
                    "{id} / {}: too many samplers (limit {})",
                    pass.name, self.gpu.max_inputs
                ));
            }
            let key = (id.clone(), step.index);
            let mut inputs = Vec::with_capacity(pass.inputs.len());
            for (input, binding) in step.inputs.into_iter().zip(&pass.inputs) {
                let read = match input {
                    Input::Source => Read::Scene,
                    Input::Depth => Read::Depth,
                    Input::Texture(key) => Read::Image(self.image(library, &key)?),
                    Input::Output(i) => Read::Result(i),
                    Input::History(i) => Read::History(i),
                };
                inputs.push((read, binding.linear));
            }
            let layout = pass.shader;
            let program = if let Some(p) = self.programs.get(&layout) {
                Rc::clone(p)
            } else {
                let shader = library
                    .shaders
                    .get(pass.shader)
                    .ok_or("missing post shader")?;
                let p = Rc::new(
                    Program::compile(
                        &self.gpu.gl,
                        crate::post::TRIANGLE,
                        shader,
                        pass.inputs.iter().map(|b| b.name.as_str()),
                    )
                    .map_err(|e| format!("{id} / {}: {e}", pass.name))?,
                );
                self.programs.insert(layout, Rc::clone(&p));
                p
            };
            let size = pass.size.map_or(self.settings.size, |s| s.map(u32::from));
            let mut old = previous.remove(&key);
            let saved = if step.history {
                history.push(self.draws.len());
                old.as_mut()
                    .and_then(|draw| draw.history.take())
                    .filter(|t| t.size == size)
            } else {
                None
            };
            let output = old
                .filter(|_| step.order < prefix && !step.dynamic)
                .and_then(|draw| draw.output);
            self.dynamic |= step.dynamic;
            self.draws.push(Draw {
                key,
                program,
                inputs,
                size,
                dynamic: step.dynamic,
                ready: output.is_some(),
                cache: step.cache,
                release: step.release,
                output,
                history: saved,
            });
        }
        drop(previous);
        self.images.retain(|_, p| Rc::strong_count(p) > 1);

        if !plan.depth {
            self.background.z = None;
        }
        if !plan.scene {
            self.background.color = None;
        }
        self.gpu.begin_plan();
        if plan.depth && self.background.z.is_none() {
            self.background.dirty = true;
            self.background.z = Some(self.gpu.target(self.settings.size)?);
        }
        if plan.scene && self.background.color.is_none() {
            self.background.dirty = true;
            self.background.color = Some(self.gpu.target(self.settings.size)?);
        }
        for i in history {
            let step = &mut self.draws[i];
            if step.history.is_none() {
                let target = self.gpu.target(step.size)?;
                self.gpu.output(Some(&target), step.size);
                self.gpu.gl.clear_color(0., 0., 0., 0.);
                self.gpu.gl.clear(Gl::COLOR_BUFFER_BIT);
                step.history = Some(target);
            }
        }
        self.ids = ids.to_vec();
        Ok(())
    }

    pub fn render(&mut self, time: f32, refresh: bool, advance: bool) -> Result<(), String> {
        let gpu = &mut self.gpu;
        let size = self.settings.size;
        if self.draws.is_empty() {
            gpu.trim();
            self.background.paint(gpu, size, time, false, None);
            return Ok(());
        }
        if self.background.dirty || self.background.moving {
            self.background.dirty = false;
            for (target, depth) in [(&self.background.color, false), (&self.background.z, true)] {
                if let Some(t) = target {
                    self.background.paint(gpu, t.size, time, depth, Some(t));
                }
            }
        }
        for i in 0..self.draws.len() {
            let step = &self.draws[i];
            if !step.dynamic && step.ready {
                continue;
            }
            let target = gpu.target(step.size)?;
            let program = &step.program;
            program.begin(step.size, time);
            for (unit, (input, linear)) in step.inputs.iter().enumerate() {
                let texture = match input {
                    Read::Scene => self.background.color.as_ref(),
                    Read::Depth => self.background.z.as_ref(),
                    Read::Image(texture) => Some(texture),
                    Read::Result(index) => self.draws[*index].output.as_ref(),
                    Read::History(index) => self.draws[*index].history.as_ref(),
                }
                .ok_or("post input released too early")?;
                gpu.bind(unit as u32, texture, *linear);
                program.input(unit, texture.size);
            }
            gpu.output(Some(&target), step.size);
            gpu.gl.draw_arrays(Gl::TRIANGLES, 0, 3);
            self.draws[i].ready = true;
            self.draws[i].output = Some(target);
            for j in 0..self.draws[i].release.len() {
                let index = self.draws[i].release[j];
                self.draws[index].output = None;
            }
        }
        let result = self
            .draws
            .last()
            .and_then(|d| d.output.as_ref())
            .ok_or("missing post output")?;
        if refresh || self.draws.last().is_some_and(|step| step.dynamic) {
            self.blit.begin(size, time);
            gpu.bind(0, result, true);
            gpu.output(None, size);
            gpu.gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        }
        if refresh {
            gpu.trim();
        }
        for step in &mut self.draws {
            if step.history.is_some() && advance {
                step.history.clone_from(&step.output);
            }
            if !step.cache {
                step.output = None;
            }
        }
        Ok(())
    }
}
