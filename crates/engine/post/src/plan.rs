//! Lower operations in declaration order. Only resolved keys enter the draw graph.
use super::{Binding, Blur, ColorMatrix, Key, Mask, Node, Operation, Pass, Recipe, valid_size};
use std::{collections::HashMap, fmt::Write};

fn binding(name: &str, input: Key, linear: bool) -> Binding {
    Binding {
        name: name.into(),
        input,
        linear,
    }
}

type BlurKey = (Key, u32, Option<[u16; 2]>);
#[derive(Default)]
struct Planner {
    nodes: Vec<Node>,
    blurs: HashMap<BlurKey, Key>,
    compositions: HashMap<Key, (Key, Key, Composition)>,
}

pub(super) struct Graph {
    pub root: Key,
    pub passes: Vec<Node>,
    pub writers: Vec<Option<Key>>,
    pub images: Vec<([u16; 2], Vec<u8>)>,
}

impl Graph {
    pub fn lower(root: Key, data: Recipe) -> Result<Self, String> {
        if let Some(e) = data.error {
            return Err(e);
        }
        let mut plan = Planner::default();
        let mut outputs = Vec::with_capacity(data.operations.len());
        let resolve = |key, outputs: &[Key]| match key {
            Key::Output(i) => outputs
                .get(i)
                .copied()
                .ok_or("invalid or forward operation reference"),
            k => Ok(k),
        };
        for op in data.operations {
            let get = |k| resolve(k, &outputs);
            let result = match op {
                Operation::Custom(mut node) => {
                    if let Some(mask) = &node.regions {
                        mask.validate()?;
                    }
                    for b in &mut node.inputs {
                        b.input = get(b.input)?;
                    }
                    plan.push(node)
                }
                Operation::Blur(input, blur) => plan.blur(get(input)?, blur)?,
                Operation::Compose {
                    input,
                    base,
                    matrix,
                    mask,
                    fraction,
                } => plan.compose(get(input)?, get(base)?, matrix, mask, fraction)?,
            };
            outputs.push(result);
        }
        let writers = data
            .history
            .into_iter()
            .map(|slot| slot.map(|k| resolve(k, &outputs)).transpose())
            .collect::<Result<_, _>>()?;
        Ok(Self {
            root: resolve(root, &outputs)?,
            passes: plan.nodes,
            writers,
            images: data.images,
        })
    }
}
impl Planner {
    fn push(&mut self, node: Node) -> Key {
        let result = Key::Output(self.nodes.len());
        self.nodes.push(node);
        result
    }
    fn blur(&mut self, input: Key, blur: Blur) -> Result<Key, String> {
        if !blur.radius.is_finite() || blur.radius < 0. || blur.size.is_some_and(|s| !valid_size(s))
        {
            return Err("invalid blur radius or resolution".into());
        }
        if blur.radius == 0. {
            return Ok(input);
        }
        let key = (input, blur.radius.to_bits(), blur.size);
        if let Some(&output) = self.blurs.get(&key) {
            return Ok(output);
        }
        let step = blur.radius / 3.230_769;
        let draw = |name, source, x: f32, y: f32| {
            let mut pass = Pass::new(
                name,
                format!(
                    "vec4 shade(vec2 uv) {{
    vec2 d = vec2({x:?}, {y:?}) / OutSize;
    vec4 c = texture(InSampler, uv) * 0.227027;
    for (int i = -1; i <= 1; i += 2) {{
        c += texture(InSampler, uv + float(i) * d * 1.384615) * 0.316216;
        c += texture(InSampler, uv + float(i) * d * 3.230769) * 0.070270;
    }}
    return c;
}}"
                ),
            )
            .node;
            pass.inputs.push(binding("In", source, true));
            pass.size = blur.size;
            pass
        };

        let x = self.push(draw("blur x", input, step, 0.));
        let y = self.push(draw("blur y", x, 0., step));
        self.blurs.insert(key, y);
        Ok(y)
    }
    fn compose(
        &mut self,
        mut input: Key,
        base: Key,
        matrix: Option<ColorMatrix>,
        mask: Option<Mask>,
        fraction: f32,
    ) -> Result<Key, String> {
        if !(0.0..=1.).contains(&fraction) {
            return Err("invalid mix".into());
        }
        if let Some(region) = &mask {
            region.validate()?;
        }
        if matrix.is_some_and(|m| !m.0.iter().flatten().all(|v| v.is_finite())) {
            return Err("invalid color matrix".into());
        }
        if fraction == 0. {
            return Ok(base);
        }
        if matrix.is_none_or(|m| m == ColorMatrix::identity())
            && (input == base || (mask.is_none() && fraction == 1.))
        {
            return Ok(input);
        }
        let mut c = Composition::default();
        if let Some((key, old_base, prev)) = self.compositions.get(&input)
            && (prev.mask.is_none() && prev.fraction == 1.
                || (*old_base == base && matrix.is_none() && mask.is_none()))
        {
            input = *key;
            c = prev.clone();
        }
        if let Some(m) = matrix {
            c.matrix = c.matrix.then(m);
        }
        if mask.is_some() {
            c.mask = mask;
        }
        c.fraction *= fraction;
        if c.matrix == ColorMatrix::identity()
            && (input == base || (c.mask.is_none() && c.fraction == 1.))
        {
            return Ok(input);
        }
        let output = self.push(c.clone().pass(input, base)?);
        self.compositions.insert(output, (input, base, c));
        Ok(output)
    }
}
#[derive(Clone)]
struct Composition {
    pub matrix: ColorMatrix,
    pub mask: Option<Mask>,
    pub fraction: f32,
}

impl Default for Composition {
    fn default() -> Self {
        Self {
            matrix: ColorMatrix::identity(),
            mask: None,
            fraction: 1.,
        }
    }
}

impl Composition {
    fn pass(self, input: Key, base: Key) -> Result<Node, String> {
        if !(0.0..=1.0).contains(&self.fraction)
            || !self.matrix.0.iter().flatten().all(|x| x.is_finite())
        {
            return Err("invalid mix or color matrix".into());
        }
        let color = self.matrix != ColorMatrix::identity();
        let blend = self.mask.is_some() || self.fraction != 1.;
        let mut code =
            String::from("vec4 shade(vec2 uv) {\n    vec4 c = texture(InSampler, uv);\n");
        if color {
            code.push_str("    c = vec4(\n");
            for (index, [r, g, b, a, offset]) in self.matrix.0.into_iter().enumerate() {
                let suffix = if index == 3 { ");" } else { "," };
                let _ = writeln!(
                    code,
                    "        dot(c, vec4({r:?}, {g:?}, {b:?}, {a:?})) + {offset:?}{suffix}"
                );
            }
        }
        let mut pass = Pass::new("compose", "").node;
        pass.inputs.push(binding("In", input, true));
        if blend {
            let _ = writeln!(code, "    float coverage = {:?};", self.fraction);
            if let Some(mask) = self.mask {
                pass.regions = Some(mask);
                code.push_str("    float d = regionDistance(logicalPosition(uv));\n    float aa = max(fwidth(d) * 0.5, 0.0001);\n    coverage *= 1.0 - smoothstep(-aa, aa, d);\n");
            }
            let original = if input == base {
                "In"
            } else {
                pass.inputs.push(binding("Original", base, false));
                "Original"
            };
            let _ = writeln!(
                code,
                "    c = mix(texture({original}Sampler, uv), c, coverage);"
            );
        }
        code.push_str("    return c;\n}");
        pass.code = code;
        Ok(pass)
    }
}
