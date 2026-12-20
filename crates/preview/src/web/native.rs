//! Leptos renders the document once per server or offline export.
use base64::display::Base64Display;
use base64::prelude::{BASE64_STANDARD, Engine as _};
use leptos::prelude::*;
use std::{
    hash::{DefaultHasher, Hasher},
    io,
    path::Path,
    process::{Command, Stdio},
};
use wasm_bindgen_cli_support::{Bindgen, Output};

/// Both responses borrow from this page for the lifetime of the server.
pub(crate) struct LivePage {
    pub html: String,
    pub module_path: String,
    pub module: Vec<u8>,
}

impl LivePage {
    pub(crate) fn new(module: Vec<u8>, bindings: &str) -> Self {
        let mut hash = DefaultHasher::new();
        hash.write(&module);
        let module_path = format!("/workbench-{:016x}.wasm", hash.finish());
        Self {
            html: render_document(&module_path, bindings, None),
            module_path,
            module,
        }
    }
}

/// Compile the live client once at server startup. Cargo tracks the source and
/// reuses the same artifact for all projects in this workspace.
pub(crate) fn live_page() -> io::Result<LivePage> {
    let build = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "rustc",
            "--locked",
            "--lib",
            "--crate-type",
            "cdylib",
            "--target",
            "wasm32-unknown-unknown",
            "--profile",
            "wasm",
            "--features",
            "wasm,server",
            "--message-format=json-render-diagnostics",
        ])
        .stderr(Stdio::inherit())
        .output()?;
    if !build.status.success() {
        return Err(io::Error::other(
            "failed to build the Leptos workbench (requires wasm32-unknown-unknown)",
        ));
    }
    for line in build.stdout.split(|byte| *byte == b'\n') {
        let Ok(event) = serde_json::from_slice::<serde_json::Value>(line) else {
            continue;
        };
        if event["reason"] == "compiler-artifact"
            && event["target"]["name"] == "forma_preview"
            && let Some(file) = event["filenames"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| f.as_str())
                .find(|name| name.ends_with(".wasm"))
        {
            let mut output = bind(Path::new(file))?;
            return Ok(LivePage::new(output.wasm_mut().emit_wasm(), output.js()));
        }
    }
    Err(io::Error::other(
        "Cargo did not produce the workbench module",
    ))
}

/// Package the project and the client linked into its WASM as one offline page.
///
/// # Errors
///
/// Reports failures while reading the module or generating its WebAssembly bindings.
pub fn offline_html(module: &Path, resources: &[u8]) -> io::Result<String> {
    let mut output = bind(module)?;
    let url = data_url(&output.wasm_mut().emit_wasm());
    let mut page = render_document(&url, output.js(), Some(resources));
    page.push_str(&crate::bundle::page_footer(&page));
    Ok(page)
}

fn bind(module: &Path) -> io::Result<Output> {
    Bindgen::new()
        .input_path(module)
        .typescript(false)
        .omit_default_module_path(true)
        .no_modules(true)
        .map_err(io::Error::other)?
        .generate_output()
        .map_err(io::Error::other)
}

fn data_url(wasm: &[u8]) -> String {
    format!(
        "data:application/wasm;base64,{}",
        Base64Display::new(wasm, &BASE64_STANDARD)
    )
}

/// The same Rust entry point mounts the client from a local path or a data URL.
fn render_document(module: &str, bindings: &str, resources: Option<&[u8]>) -> String {
    let resources = resources.map(|bytes| {
        view! { <script type="application/octet-stream" id="resources">{BASE64_STANDARD.encode(bytes)}</script> }
    });
    view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8"/>
                <meta name="color-scheme" content="light dark"/>
                <meta name="viewport" content="width=device-width,initial-scale=1"/>
                <title>"Forma Preview"</title>
                <style>{include_str!("style.css")}</style>
                <script type="text/plain" id="font-license">{include_str!("../../fonts/OFL.txt")}</script>
            </head>
            <body>
                <noscript>"Forma Preview requires JavaScript and WebAssembly."</noscript>
                {resources}
                <script id="wasm" data-module=module>{bindings}</script>
                <script type="module">
                    "await wasm_bindgen({module_or_path: document.getElementById('wasm').dataset.module});"
                </script>
            </body>
        </html>
    }.to_html()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_documents_use_the_same_browser_entry_point() {
        let bindings = "const sample = x => x < 4 && x > 1;";
        let live = LivePage::new(b"\0asm".to_vec(), bindings);
        let offline = render_document(&data_url(&live.module), bindings, Some(&[255, 0, 1]));
        assert!(live.html.contains(&live.module_path));
        assert!(!live.html.contains("data:application/wasm;"));
        assert!(!live.html.contains(r#"id="resources""#));
        assert!(offline.contains("data:application/wasm;base64,AGFzbQ=="));
        assert!(offline.contains(r#"id="resources""#));
        assert!(offline.contains("/wAB"));
        for page in [live.html, offline] {
            assert!(page.starts_with("<!DOCTYPE html>"));
            assert!(page.contains(bindings));
            assert!(page.contains(include_str!("style.css")));
            assert!(page.contains(include_str!("../../fonts/OFL.txt")));
        }
    }

    #[test]
    fn module_url_tracks_the_served_bytes() {
        let path = LivePage::new(vec![0, 1], "a").module_path;
        assert_eq!(path, LivePage::new(vec![0, 1], "b").module_path);
        assert_ne!(path, LivePage::new(vec![0, 2], "a").module_path);
    }
}
