//! Short, user-triggered notes. The audio graph stays dormant in silent apps.
use crate::PreviewNotes;
use wasm_bindgen::JsValue;
use web_sys::{AudioContext, AudioContextState, OscillatorType};

#[derive(Default)]
pub(super) struct Synth {
    context: Option<AudioContext>,
    last: Option<(u64, u64)>,
}

impl Synth {
    pub fn stop(&mut self) {
        self.last = None;
        if let Some(context) = self.context.take() {
            let _ = context.close();
        }
    }

    pub fn update(&mut self, connection: u64, notes: Option<&PreviewNotes>) -> Result<(), JsValue> {
        let attack = notes.map(|notes| (connection, notes.id));
        if self.last == attack {
            return Ok(());
        }
        if notes.is_none() || self.last.is_some_and(|(player, _)| player != connection) {
            self.last = None;
            if let Some(context) = self.context.take() {
                let _ = context.close()?;
            }
        }
        let Some(notes) = notes else { return Ok(()) };
        if notes.volume == 0 {
            self.last = attack;
            return Ok(());
        }
        let level = f32::from(notes.volume.min(100)) / 100.;
        let context = match &self.context {
            Some(context) => context,
            None => self.context.insert(AudioContext::new()?),
        };
        if context.state() == AudioContextState::Suspended {
            let _ = context.resume()?;
        }
        let now = context.current_time();
        for &pitch in notes.pitches.iter().filter(|&&note| note <= 127).take(8) {
            let oscillator = context.create_oscillator()?;
            oscillator.set_type(OscillatorType::Triangle);
            oscillator
                .frequency()
                .set_value(440. * 2_f32.powf((f32::from(pitch) - 69.) / 12.));
            let volume = context.create_gain()?;
            let gain = volume.gain();
            gain.set_value_at_time(0., now)?;
            gain.linear_ramp_to_value_at_time(0.12 * level, now + 0.006)?;
            gain.exponential_ramp_to_value_at_time(0.0001, now + 0.42)?;
            oscillator.connect_with_audio_node(&volume)?;
            volume.connect_with_audio_node(&context.destination())?;
            oscillator.start()?;
            oscillator.stop_with_when(now + 0.43)?;
        }
        self.last = attack;
        Ok(())
    }
}

impl Drop for Synth {
    fn drop(&mut self) {
        self.stop();
    }
}
