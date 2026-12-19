use base64::prelude::{BASE64_STANDARD, Engine as _};
use forma::preview::{PreviewApp, PreviewBundle, PreviewSession};
use serde_json::Value;
use std::{env, fs};

fn validate_module(html: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (_, data) = html
        .split_once(r#"data-module="data:application/wasm;base64,"#)
        .ok_or("missing embedded WASM module")?;
    let (encoded, _) = data.split_once('"').ok_or("unterminated WASM data URL")?;
    let bytes = BASE64_STANDARD
        .decode(encoded)
        .map_err(|error| format!("invalid WASM base64: {error}"))?;
    use wasmparser::types::EntityType;
    let module = wasmparser::validate(&bytes)?;
    let exports: std::collections::BTreeMap<_, _> = module
        .as_ref()
        .core_exports()
        .ok_or("expected a core WebAssembly module")?
        .collect();
    if !matches!(exports.get("memory"), Some(EntityType::Memory(_))) {
        return Err("missing exported player memory".into());
    }
    for name in [
        "__wbindgen_start",
        "previewwasm_new",
        "previewwasm_info",
        "previewwasm_render",
        "previewwasm_request",
        "previewwasm_pixels_hd",
    ] {
        if !matches!(
            exports.get(name),
            Some(EntityType::Func(_) | EntityType::FuncExact(_))
        ) {
            return Err(format!("missing player function {name}").into());
        }
    }
    Ok(())
}

#[test]
fn rejects_truncated_and_empty_modules() {
    for data in ["AGFzbQ==", "AGFzbQEAAAA="] {
        let html =
            format!(r#"<script data-module="data:application/wasm;base64,{data}"></script>"#);
        assert!(validate_module(&html).is_err());
    }
}

#[test]
fn rejects_valid_wasm_without_player_functions() {
    // A module exporting one page of memory and no functions.
    let module = b"\0asm\x01\0\0\0\x05\x03\x01\0\x01\x07\x0a\x01\x06memory\x02\0";
    let encoded = BASE64_STANDARD.encode(module);
    let html = format!(r#"<script data-module="data:application/wasm;base64,{encoded}"></script>"#);
    let error = validate_module(&html).unwrap_err();
    assert!(error.to_string().contains("missing player function"));
}

// xtask supplies the published document. Plain cargo test builds the same assets locally.
pub fn start<A: PreviewApp>(
    app: A,
    title: &str,
    build: impl FnOnce(&A) -> PreviewBundle,
) -> (PreviewSession<A>, Value) {
    let bundle = if let Some(path) = env::var_os("FORMA_PREVIEW_HTML") {
        let html = fs::read_to_string(path).unwrap();
        validate_module(&html).expect("invalid offline player");
        let (_, resources) = html
            .split_once(r#"id="resources""#)
            .expect("missing resources");
        let (_, body) = resources.split_once('>').unwrap();
        let (encoded, _) = body.split_once('<').unwrap();
        PreviewBundle::decode(&BASE64_STANDARD.decode(encoded).unwrap()).unwrap()
    } else {
        build(&app)
    };
    let mut session = PreviewSession::with_app(app, bundle);
    let info: Value = serde_json::from_str(&session.info().unwrap()).unwrap();
    assert_eq!(info["title"], title);
    let initial = render(&mut session);
    let frame = &initial["frame"];
    let dimension = |key: &str| {
        u32::try_from(frame[key].as_u64().unwrap() * frame["density"].as_u64().unwrap()).unwrap()
    };
    let (width, height) = (dimension("width"), dimension("height"));
    let pixels = session.pixels_hd().unwrap();
    assert!(width > 0 && height > 0);
    assert_eq!(pixels.len(), width as usize * height as usize * 4);
    (session, initial)
}

pub fn render(session: &mut PreviewSession<impl PreviewApp>) -> Value {
    serde_json::from_str(&session.render().unwrap()).unwrap()
}

pub fn click(
    session: &mut PreviewSession<impl PreviewApp>,
    state: &Value,
    target: impl Fn(&Value) -> bool,
) -> Value {
    let node = state["frame"]["semantics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| !node["target"].is_null() && target(node))
        .expect("missing control");
    let generation = serde_json::from_value(state["generation"].clone()).unwrap();
    let index = serde_json::from_value(node["target"]["index"].clone()).unwrap();
    session.dispatch(generation, index).unwrap();
    render(session)
}
