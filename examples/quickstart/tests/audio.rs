//! Exercise the audio panel through its public program and preview interfaces.
use forma_quickstart::{audio, workbench};

#[test]
fn reset_restores_the_initial_setting() {
    let app = audio::program();
    let mut store = app.store();
    assert!(!store.model());

    let _ = store.update(&app, audio::Msg::SetMuted(true));
    assert!(*store.model());

    let _ = store.update(&app, audio::Msg::Reset);
    assert!(!store.model());
}

#[test]
fn the_workbench_can_replay_the_pack() -> Result<(), Box<dyn std::error::Error>> {
    let bench = workbench()?;
    let atlas = bench.build_atlas()?;
    bench.validate(atlas.index())?;
    Ok(())
}
