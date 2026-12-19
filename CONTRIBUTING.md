# Contributing to Forma

[Find the code and tests](#find-the-code-and-run-a-test) · [Edit the guides](#edit-the-guides-and-examples) · [Commit messages](#commit-messages) · [Open a pull request](#open-a-pull-request)

## Report a bug or suggest a feature

Use the [private reporting instructions](SECURITY.md) for security issues.

Include the Forma revision and the smallest [example](examples/README.md) or `Program` that reproduces the bug. List the steps, the expected result and what happened.

- In the **browser preview**, name the browser, view and viewport. For a missed click, turn on [Show hit regions](docs/preview.md#inspect-a-frame) and capture the target under the pointer.
- In **Minecraft**, include the Pumpkin revision, Minecraft version and how the player loaded the resource pack. For multiplayer issues, describe what each player did and saw.

For a new API, show how a plugin would call it and which [surfaces](crates/forma/guide/surfaces.md) need it.

## Find the code and run a test

Install [rustup](https://rustup.rs/) and run commands from the repository root. The [workspace toolchain](rust-toolchain.toml) selects Rust, rustfmt, Clippy and the WebAssembly target.

| Code to change | Tests to extend | Command |
| --- | --- | --- |
| [Widgets](crates/widgets/src/) | [Control behavior](crates/forma/tests/widgets.rs) | `cargo test --locked -p forma --test widgets` |
| [Layout](crates/engine/layout/src/) | [Sizing and hit regions](crates/forma/tests/layout.rs) | `cargo test --locked -p forma --test layout` |
| [Runtime](crates/engine/runtime/src/) | [Messages and commands](crates/forma/tests/program.rs) | `cargo test --locked -p forma --test program` |
| [Workbench](crates/preview/src/workbench/) | [Player state and navigation](crates/forma/tests/workbench.rs) | `cargo test --locked -p forma --features preview-build --test workbench` |
| [Preview input](crates/preview/src/session/input.rs) | [Clicks and key presses](crates/preview/tests/input.rs) | `cargo test --locked -p forma-preview --features build --test input` |
| [Plugin runtime](crates/pumpkin/src/) | [Mounts](crates/pumpkin/src/api/mount/tests.rs) and [world panels](crates/pumpkin/src/world/viewer.rs) | `cargo test --locked -p forma-pumpkin --lib` |
| [Dependencies and features](docs/development.md#build-and-runtime-boundaries) | [Crate boundaries](crates/forma/tests/architecture.rs) | `cargo test --locked -p forma --test architecture` |

If Cargo reports zero tests, check the feature flag. `forma` uses `preview-build` for workbench tests. `forma-preview` uses `build` for input tests. See the [source map](docs/development.md#follow-a-view-through-the-source) for other parts of the UI.

### Trace a slider change

The [slider](crates/widgets/src/controls.rs) uses its allocated width to turn a click into a value. Run just its [integration tests](crates/forma/tests/widgets.rs) by appending `slider` to the test command.

```sh
cargo test --locked -p forma --test widgets slider
```

In `flexible_slider_uses_the_allocated_width_and_can_drag_outside`, the slider occupies half the panel. A press one quarter along its track sends `25` on a `0..=100` range. Dragging past the right edge sends `100`.

For a bug fix, first reproduce the failure in a test. Assert the message sent or [check the next frame](crates/forma/guide/testing.md#click-a-control-and-verify-the-next-frame). Apply the fix and rerun the test.

## Edit the guides and examples

- **Public API** — Update the [rustdoc on the item](docs/development.md#write-and-test-api-documentation). For a new control, check the [widget exports](crates/widgets/src/lib.rs) and [prelude](crates/forma/src/prelude.rs), then link a runnable example from the [control index](crates/forma/README.md#find-a-control).
- **Guides** — Markdown and rustdoc share the [chapter files](crates/forma/guide/). Run `cargo test --locked -p forma --features preview-build --doc` to test their examples.
- **Examples** — List the purpose and command in the [index](examples/README.md). Put the walkthrough in the example’s README. For Quickstart, `cargo test --locked -p forma-quickstart --test audio` tests the model and `cargo run --locked -p forma-quickstart -- check` validates the resources.

## Commit messages

Follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/). Use `type(scope): summary` or `type: summary`. Write the type in lowercase. The optional scope names the area you changed. Start the English summary with an imperative verb and omit the final period.

| Change | Example subject |
| --- | --- |
| New capability | `feat(plugin): support per-player scrolling on world panels` |
| Bug fix | `fix(widgets): use the allocated slider width for clicks` |
| Performance | `perf(layout): reuse measurements across frames` |
| Internal reorganization | `refactor(runtime): extract page history from the session` |
| Tests only | `test(preview): cover focus restoration after navigation` |
| Documentation | `docs: add a contributor guide` |
| Tooling or dependencies | `build: update the pinned Rust toolchain` |

Use the body to explain why a change was needed. Separate it from the subject with a blank line. For a breaking change, add `!` before the colon and show the migration in a `BREAKING CHANGE:` footer.

```text
feat(widgets)!: accept an inclusive range in slider

BREAKING CHANGE: Replace slider(min, max, value, change) with
slider(min..=max, value, change).
```

## Open a pull request

Describe what changed, give steps to verify it and list the checks you ran. For visual changes, compare screenshots at the same viewport size. For breaking API changes, show how to update an existing call.

Choose [additional checks](docs/development.md#development-checks) based on what changed.

- For changes across crates, run `cargo xtask lint` and `cargo test --locked --workspace --all-features`.
- For offline previews, run `cargo xtask parity`. Check [browser behavior](docs/development.md#browser-and-release-checks) when changing the workbench.
- For game-specific behavior, test the [Demo plugin](examples/demo/README.md#install-on-pumpkin) and describe what you saw in Minecraft.
