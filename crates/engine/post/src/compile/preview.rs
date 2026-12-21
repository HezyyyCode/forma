//! Compact browser program table.
use super::{Compiled, Key, PreparedPass};
use crate::wire::{self as post, Resources};
use base64::prelude::{BASE64_STANDARD, Engine as _};

impl Compiled {
    /// Consume the plans to build offline or live preview resources.
    pub fn into_preview(self) -> Resources {
        let mut web = Resources {
            external: self.external,
            ..Default::default()
        };
        let mut shaders = std::collections::HashMap::new();
        for (id, plan) in self.plans {
            let mut chain = Vec::with_capacity(plan.passes.len());
            for PreparedPass { pass, browser, .. } in plan.passes {
                let next = shaders.len();
                let shader = *shaders.entry(browser).or_insert(next);
                let inputs = pass
                    .inputs
                    .into_iter()
                    .map(|b| post::Binding {
                        name: b.name,
                        linear: b.linear,
                        input: match b.input {
                            Key::Source => post::Input::Source,
                            Key::Depth => post::Input::Depth,
                            Key::Output(i) => post::Input::Output(i),
                            Key::History(i) => post::Input::History(i),
                            Key::Texture(i) => post::Input::Texture(plan.textures[&i].name.clone()),
                        },
                    })
                    .collect();
                chain.push(post::Pass {
                    name: pass.name,
                    inputs,
                    size: pass.size,
                    shader,
                    clock: pass.clock,
                });
            }
            web.effects.insert(id, chain);
            for texture in plan.textures.into_values() {
                web.textures
                    .entry(texture.name)
                    .or_insert_with(|| post::Texture {
                        size: texture.size,
                        rgba: BASE64_STANDARD.encode(texture.rgba),
                    });
            }
        }
        // Preserve first-use order without cloning shader sources.
        web.shaders.resize_with(shaders.len(), String::new);
        for (source, index) in shaders {
            web.shaders[index] = source;
        }
        web
    }
}
