//! Lower once into the vanilla post-chain format and a browser pass table.
use super::plan::Graph;
use super::{Binding, Definition, Key, Node, PostEffect, shader::Validator};
mod pack;
mod preview;
use sha1::{Digest, Sha1};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

/// Validated portable plans. Emit either or both formats without repeating validation.
#[derive(Default)]
pub struct Compiled {
    external: BTreeSet<String>,
    plans: BTreeMap<String, Plan>,
}

struct Plan {
    passes: Vec<PreparedPass>,
    textures: BTreeMap<usize, Texture>,
}

struct Texture {
    name: String,
    size: [u16; 2],
    rgba: Vec<u8>,
}

/// Validate and plan all effects, including both shader profiles.
/// # Errors
/// Returns diagnostics for conflicts, invalid graphs or nonportable shaders.
pub fn compile(effects: &[PostEffect]) -> io::Result<Compiled> {
    let mut compiled = Compiled::default();
    let mut validator = Validator::default();
    let mut recipes = BTreeMap::new();
    for effect in effects {
        let id = effect.id.as_str();
        let definition = match effect.definition {
            Definition::Shared(f) => {
                let fx = crate::Builder {
                    data: Default::default(),
                };
                let root = f(&fx).key;
                Some((root, fx.data.into_inner()))
            }
            Definition::External => None,
        };
        if recipes
            .get(id)
            .is_some_and(|previous| previous != &definition)
        {
            return Err(io::Error::other(format!("conflicting post effect {id}")));
        }
        recipes.insert(id.to_owned(), definition);
    }
    for (id, recipe) in recipes {
        let Some((root, data)) = recipe else {
            compiled.external.insert(id);
            continue;
        };

        let plan = Graph::lower(root, data)
            .map_err(io::Error::other)
            .and_then(|graph| Plan::new(graph, &mut validator))
            .map_err(|e| io::Error::other(format!("{id}: {e}")))?;
        compiled.plans.insert(id, plan);
    }
    Ok(compiled)
}

fn identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

struct PreparedPass {
    pass: Node,
    game: String,
    browser: String,
}

fn copy(key: Key) -> Node {
    Node {
        name: "resolve".into(),
        code: "vec4 shade(vec2 uv){return texture(InSampler,uv);}".into(),
        inputs: vec![Binding {
            name: "In".into(),
            input: key,
            linear: true,
        }],
        size: None,
        clock: false,
        regions: None,
    }
}

fn prepare(
    mut passes: Vec<Node>,
    root: Key,
    writers: Vec<Option<Key>>,
    textures: usize,
    validator: &mut Validator,
) -> io::Result<Vec<PreparedPass>> {
    let writers = writers
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| io::Error::other("missing history writer"))?;
    let mut shaders = Vec::new();
    for (i, p) in passes.iter().enumerate() {
        let invalid = |reason: &str| io::Error::other(format!("pass '{}' ({i}): {reason}", p.name));
        if p.size.is_some_and(|s| !crate::valid_size(s)) {
            return Err(invalid("invalid size"));
        }
        let mut names = BTreeSet::new();
        for b in &p.inputs {
            let valid = match b.input {
                Key::Output(j) => j < i,
                Key::History(j) => j < writers.len(),
                Key::Texture(j) => j < textures,
                _ => true,
            };
            if !valid || !identifier(&b.name) || b.name == "Out" || !names.insert(&b.name) {
                return Err(invalid(&format!("invalid or duplicate input '{}'", b.name)));
            }
        }
        shaders.push(p.shaders(validator).map_err(|e| invalid(&e))?);
    }
    if root == Key::Source {
        return Ok(Vec::new());
    }
    // Follow previous-frame edges once. Only live, non-pass writers need a copy.
    let mut live = BTreeSet::new();
    let mut history = BTreeMap::new();
    let mut stack = vec![root];
    let missing = || io::Error::other("invalid effect graph reference");
    while let Some(key) = stack.pop() {
        match key {
            Key::Output(i) if live.insert(i) => {
                stack.extend(
                    passes
                        .get(i)
                        .ok_or_else(missing)?
                        .inputs
                        .iter()
                        .map(|b| b.input),
                );
            }
            Key::History(slot) if !history.contains_key(&slot) => {
                let writer = *writers.get(slot).ok_or_else(missing)?;
                let i = if let Key::Output(i) = writer {
                    i
                } else {
                    let i = passes.len();
                    passes.push(copy(writer));
                    i
                };
                history.insert(slot, i);
                stack.push(Key::Output(i));
            }
            _ => {}
        }
    }
    // Both backends sample fixed-size results back to the viewport. A later
    // live history writer also requires an explicit final read of the root.
    let resolved = match root {
        Key::Output(i) => {
            live.last() == Some(&i) && passes.get(i).ok_or_else(missing)?.size.is_none()
        }
        _ => false,
    };
    if !resolved {
        live.insert(passes.len());
        passes.push(copy(root));
    }
    for p in &passes[shaders.len()..] {
        shaders.push(p.shaders(validator).map_err(io::Error::other)?);
    }
    let indices: BTreeMap<_, _> = live
        .into_iter()
        .enumerate()
        .map(|(new, old)| (old, new))
        .collect();
    let mut plan = Vec::with_capacity(indices.len());
    for (i, (mut pass, (game, browser))) in passes.into_iter().zip(shaders).enumerate() {
        if !indices.contains_key(&i) {
            continue;
        }
        for b in &mut pass.inputs {
            match &mut b.input {
                Key::Output(j) => *j = *indices.get(j).ok_or_else(missing)?,
                Key::History(j) => {
                    *j = *indices
                        .get(history.get(j).ok_or_else(missing)?)
                        .ok_or_else(missing)?
                }
                _ => {}
            }
        }
        plan.push(PreparedPass {
            pass,
            game,
            browser,
        });
    }
    Ok(plan)
}

impl Plan {
    fn new(graph: Graph, validator: &mut Validator) -> io::Result<Self> {
        let Graph {
            root,
            passes,
            writers,
            images,
        } = graph;
        let passes = prepare(passes, root, writers, images.len(), validator)?;
        let used: BTreeSet<_> = passes
            .iter()
            .flat_map(|p| &p.pass.inputs)
            .filter_map(|b| {
                if let Key::Texture(i) = b.input {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        let mut textures = BTreeMap::new();
        for (i, (size, rgba)) in images.into_iter().enumerate() {
            let [w, h] = size;
            if !crate::valid_size(size) || rgba.len() != usize::from(w) * usize::from(h) * 4 {
                return Err(io::Error::other("invalid RGBA8 texture"));
            }
            if used.contains(&i) {
                let hash = Sha1::new()
                    .chain_update(w.to_le_bytes())
                    .chain_update(h.to_le_bytes())
                    .chain_update(&rgba)
                    .finalize();
                textures.insert(
                    i,
                    Texture {
                        name: asset_name(&hash),
                        size,
                        rgba,
                    },
                );
            }
        }
        Ok(Self { passes, textures })
    }
}

fn asset_name(hash: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut name = String::from("forma_");
    for byte in hash {
        let _ = write!(name, "{byte:02x}");
    }
    name
}
