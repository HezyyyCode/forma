use super::{Node, wire::TRIANGLE};
use std::fmt::Write;

fn logical() -> String {
    use forma_model::{CANVAS_HEIGHT as H, CANVAS_WIDTH as W};
    format!(
        "
float canvasScale() {{ return min(OutSize.x / {W}.0, OutSize.y / {H}.0); }}
vec2 logicalPosition(vec2 uv) {{
    return (uv - 0.5) * OutSize * vec2(1.0, -1.0) / canvasScale() + vec2({W}.0, {H}.0) * 0.5;
}}
"
    )
}

#[derive(Default)]
pub(super) struct Validator(std::collections::HashSet<String>);

impl Node {
    pub(super) fn shaders(&self, cache: &mut Validator) -> Result<(String, String), String> {
        check_shared(&self.code)?;
        let mask = self
            .regions
            .as_ref()
            .map(super::Mask::glsl)
            .unwrap_or_default();
        let game = self.wrap(false, &mask);
        let web = self.wrap(true, &mask);
        if !cache.0.contains(&game) {
            let expanded;
            let native = if self.clock {
                expanded = game.replacen("#include <minecraft:globals.glsl>", GLOBALS, 1);
                &expanded
            } else {
                &game
            };
            validate("", native, true).map_err(|e| format!("Minecraft: {e}"))?;
            cache.0.insert(game.clone());
        }
        if !cache.0.contains(&web) {
            validate(TRIANGLE, &web, false).map_err(|e| format!("WebGL: {e}"))?;
            cache.0.insert(web.clone());
        }
        Ok((game, web))
    }
    fn wrap(&self, web: bool, mask: &str) -> String {
        let mut source = if web {
            String::from(
                "#version 300 es\nprecision highp float;\nprecision highp sampler2D;\nin vec2 texCoord;\nout vec4 fragColor;\n",
            )
        } else {
            String::from(
                "#version 330\n#extension GL_ARB_separate_shader_objects : require\nlayout(location = 0) in vec2 texCoord;\nlayout(location = 0) out vec4 fragColor;\n",
            )
        };
        if self.clock {
            source.push_str(if web {
                "uniform float Time;\n"
            } else {
                "#include <minecraft:globals.glsl>\n#define Time (GameTime * 1200.0)\n"
            });
        }
        for binding in &self.inputs {
            let _ = writeln!(source, "uniform sampler2D {}Sampler;", binding.name);
        }
        if !web {
            source.push_str("layout(std140) uniform SamplerInfo {\n");
        }
        let prefix = if web { "uniform " } else { "    " };
        let _ = writeln!(source, "{prefix}vec2 OutSize;");
        for binding in &self.inputs {
            let _ = writeln!(source, "{prefix}vec2 {}Size;", binding.name);
        }
        if !web {
            source.push_str("};\n");
        }
        source.push_str(&logical());
        source.push_str(mask);
        source.push_str("#line 1\n");
        source.push_str(&self.code);
        source.push_str("\nvoid main() { fragColor = shade(texCoord); }\n");
        source
    }
}

// Version, extension and conditional compilation belong to the platform wrapper.
pub(super) fn check_shared(source: &str) -> Result<(), String> {
    if source.lines().any(|s| s.trim_end().ends_with('\\')) {
        return Err("line continuations are reserved".into());
    }
    let mut block = false;
    for (i, line) in source.lines().enumerate() {
        let mut rest = line;
        while !rest.is_empty() {
            if block {
                let Some((_, tail)) = rest.split_once("*/") else {
                    break;
                };
                block = false;
                rest = tail;
                continue;
            }
            let end = rest.find('/').unwrap_or(rest.len());
            let text = &rest[..end];
            let tokens = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
            for token in tokens {
                let reason = match token {
                    "discard" => {
                        "discard leaves undefined pixels. Return a color or sample the base image"
                    }
                    "GL_ES" | "__VERSION__" | "uniform" | "layout" | "precision" | "main" => {
                        "platform directives, entry points and bindings are reserved"
                    }
                    _ => continue,
                };
                return Err(format!("shared GLSL line {}: {reason}", i + 1));
            }
            if text.contains(['#', '\\']) {
                return Err(format!(
                    "shared GLSL line {}: platform directives are reserved",
                    i + 1
                ));
            }
            rest = &rest[end..];
            if rest.starts_with("//") || rest.is_empty() {
                break;
            }
            block = rest.starts_with("/*");
            rest = &rest[if block { 2 } else { 1 }..];
        }
    }
    Ok(())
}

// Match the vanilla uniform layout for native validation without a client installation.
const GLOBALS: &str = "layout(std140) uniform Globals {
    ivec3 CameraBlockPos; float GlintAlpha;
    vec3 CameraOffset; float GameTime;
    vec2 ScreenSize; int MenuBlurRadius; int UseRgss;
};";

fn validate(vertex: &str, fragment: &str, minecraft: bool) -> Result<(), String> {
    use glslang::{Compiler, CompilerOptions, ShaderInput, ShaderSource, ShaderStage, Target};
    let compiler = Compiler::acquire().ok_or("GLSL compiler unavailable")?;
    let options = CompilerOptions {
        target: Target::None(None),
        ..Default::default()
    };
    let stage = |source: &str, kind| {
        if source.contains('\0') {
            return Err("NUL in shader".to_owned());
        }
        let source = ShaderSource::from(source);
        let expected = if minecraft {
            (330, glslang::GlslProfile::None)
        } else {
            (300, glslang::GlslProfile::ES)
        };
        if source.parse_profile() != Some(expected) {
            return Err("wrong GLSL profile".to_owned());
        }
        let input = ShaderInput::new::<(&str, Option<&str>)>(&source, kind, &options, None, None)
            .map_err(|e| e.to_string())?;
        compiler.create_shader(input).map_err(|e| e.to_string())
    };
    let vertex = stage(
        if vertex.is_empty() {
            "#version 330\n#extension GL_ARB_separate_shader_objects : require\nlayout(location=0) out vec2 texCoord; void main(){texCoord=vec2(0.0);gl_Position=vec4(0.0);}"
        } else {
            vertex
        },
        ShaderStage::Vertex,
    )?;
    let fragment = stage(fragment, ShaderStage::Fragment)?;
    let mut program = compiler.create_program();
    program.add_shader(&vertex);
    program.add_shader(&fragment);
    program.link().map_err(|e| e.to_string())
}
