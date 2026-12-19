//! Check the workspace graph, including optional and platform-specific edges.
#![cfg(not(target_arch = "wasm32"))]

use serde_json::{Value, json};
use std::{collections::HashSet, path::Path, process::Command};

fn metadata() -> Result<Value, Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args([
            "metadata",
            "--offline",
            "--locked",
            "--no-deps",
            "--format-version=1",
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

// These are permitted direct dependencies. Cargo may select a subset for
// a specific feature set or target.
fn allowed(from: &str, to: &str, optional: bool, engine: &HashSet<&str>) -> bool {
    if to == "forma-i18n-macros" {
        return from == "forma-i18n";
    }
    match from {
        "forma-model" => to == "forma-i18n",
        "forma-widgets" | "forma-scene" | "forma-vector" => to == "forma-model",
        "forma-layout" => matches!(to, "forma-model" | "forma-scene"),
        "forma-assets" => {
            matches!(to, "forma-model" | "forma-scene") || (to == "forma-vector" && optional)
        }
        "forma-font-compiler" => matches!(
            to,
            "forma-model" | "forma-scene" | "forma-vector" | "forma-assets"
        ),
        "forma-render" => matches!(
            to,
            "forma-assets"
                | "forma-font-compiler"
                | "forma-layout"
                | "forma-model"
                | "forma-scene"
                | "forma-vector"
        ),
        "forma-runtime" => matches!(to, "forma-render" | "forma-model" | "forma-i18n"),
        "forma-preview" => engine.contains(to),
        "forma" => {
            engine.contains(to) || to == "forma-widgets" || (to == "forma-preview" && optional)
        }
        "xtask" => to == "forma-native-fonts",
        "forma-native-fonts" => to == "forma-scene",
        "forma-tools" => matches!(
            to,
            "forma-model"
                | "forma-assets"
                | "forma-render"
                | "forma-preview"
                | "forma-native-fonts"
        ),
        "forma-pumpkin" => matches!(
            to,
            "forma" | "forma-model" | "forma-render" | "forma-runtime" | "forma-i18n"
        ),
        "forma-host" => to == "forma-pumpkin",
        _ => false,
    }
}

#[test]
fn workspace_dependencies_follow_the_ui_layers() {
    let graph = metadata().unwrap();
    let packages = graph["packages"].as_array().unwrap();
    let defaults = graph["workspace_default_members"].as_array().unwrap();
    let root = Path::new(graph["workspace_root"].as_str().unwrap());
    let names: HashSet<_> = packages
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    let engine: HashSet<_> = packages
        .iter()
        .filter(|p| {
            Path::new(p["manifest_path"].as_str().unwrap()).starts_with(root.join("crates/engine"))
        })
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert!(engine.contains("forma-model"));

    let examples: HashSet<_> = packages
        .iter()
        .filter(|p| {
            Path::new(p["manifest_path"].as_str().unwrap()).starts_with(root.join("examples"))
        })
        .map(|p| p["name"].as_str().unwrap())
        .collect();

    for package in packages {
        let from = package["name"].as_str().unwrap();
        assert_eq!(
            package["version"], "1.0.0",
            "inconsistent version for {from}"
        );
        let deps = package["dependencies"].as_array().unwrap();
        let is_example = examples.contains(from);
        assert_eq!(
            defaults.contains(&package["id"]),
            Path::new(package["manifest_path"].as_str().unwrap()).starts_with(root.join("crates")),
            "unexpected default workspace membership for {from}"
        );
        if is_example {
            for target in package["targets"].as_array().unwrap() {
                assert_ne!(
                    target["kind"],
                    json!(["example"]),
                    "{from} contains a nested Cargo example"
                );
            }
        }
        let has_script = package["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["kind"] == json!(["custom-build"]));
        assert_eq!(
            has_script,
            from == "forma-pumpkin",
            "unexpected build script layout for {from}"
        );
        for dep in deps {
            let to = dep["name"].as_str().unwrap();
            assert_ne!(
                dep["kind"], "build",
                "{from} has a build dependency on {to}"
            );
            assert!(!examples.contains(to), "{from} depends on example {to}");
            assert_ne!(to, "xtask", "{from} depends on workspace tooling");
            if !names.contains(to) || (dep["kind"] == "dev" && !is_example) {
                continue;
            }
            let permitted = if is_example {
                matches!(to, "forma" | "forma-tools" | "forma-pumpkin")
            } else {
                allowed(from, to, dep["optional"] == true, &engine)
            };
            assert!(permitted, "unexpected workspace dependency {from} -> {to}");
        }
    }
}

#[test]
fn preview_and_svg_frontends_are_enabled_at_their_entry_points() {
    let graph = metadata().unwrap();
    let packages = graph["packages"].as_array().unwrap();
    let features = |name: &str| &packages.iter().find(|p| p["name"] == name).unwrap()["features"];
    let facade = features("forma");
    assert_eq!(facade["default"], json!([]));
    assert_eq!(facade["preview"], json!(["dep:forma-preview"]));
    assert_eq!(
        facade["preview-wasm"],
        json!(["preview", "forma-preview/wasm"])
    );
    assert_eq!(
        facade["preview-build"],
        json!(["preview", "forma-preview/build"])
    );
    assert_eq!(
        facade["preview-server"],
        json!(["preview-build", "forma-preview/server"])
    );
    let preview = features("forma-preview");
    assert_eq!(preview["default"], json!([]));
    assert_eq!(preview["build"], json!(["forma-render/catalog"]));
    for feature in ["server", "wasm"] {
        assert!(
            preview[feature]
                .as_array()
                .unwrap()
                .contains(&json!("dep:leptos"))
        );
    }
    for package in packages {
        let from = package["name"].as_str().unwrap();
        for dep in package["dependencies"].as_array().unwrap() {
            if dep["name"] == "leptos" {
                assert_eq!(from, "forma-preview");
                assert_eq!(dep["optional"], true);
                let target = dep["target"].as_str().unwrap();
                assert!(matches!(
                    (target, dep["features"][0].as_str().unwrap()),
                    (r#"cfg(target_arch = "wasm32")"#, "csr")
                        | (r#"cfg(not(target_arch = "wasm32"))"#, "ssr")
                ));
                assert_eq!(dep["features"].as_array().unwrap().len(), 1);
            }
            if dep["name"] == "forma-vector" && dep["kind"].is_null() {
                assert_eq!(
                    dep["uses_default_features"], false,
                    "{from} pulls in SVG by default"
                );
                let svg = dep["features"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == "svg");
                assert_eq!(
                    svg,
                    from == "forma",
                    "unexpected SVG feature selection by {from}"
                );
            }
        }
    }
}
