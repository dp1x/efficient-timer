//! Audio alerts: a pure-Rust synthesized chime plus optional custom sound files.
//!
//! All playback happens on a dedicated worker thread so the timing daemon never
//! blocks on device setup or decoding. With no audio device the worker logs a
//! warning and alerts degrade gracefully to visual/toast notifications.

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::time::Duration;

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender, TrySendError};
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use tracing::warn;

/// Sample rate of the synthesized chime.
pub const SAMPLE_RATE: u32 = 44_100;

/// Commands accepted by the audio worker.
#[derive(Debug, Clone)]
pub enum AudioCommand {
    PlayAlert {
        sound: Option<PathBuf>,
        looping: bool,
    },
    Preview {
        sound: Option<PathBuf>,
    },
    Stop,
}

/// Cloneable handle to the audio worker.
#[derive(Debug, Clone)]
pub struct AudioHandle {
    tx: Sender<AudioCommand>,
}

impl AudioHandle {
    /// Play an alert, optionally looping until stopped.
    pub fn play_alert(&self, sound: Option<PathBuf>, looping: bool) {
        self.send(AudioCommand::PlayAlert { sound, looping });
    }

    /// Play a one-shot preview of a sound (or the default chime).
    pub fn preview(&self, sound: Option<PathBuf>) {
        self.send(AudioCommand::Preview { sound });
    }

    /// Stop any playing alert.
    pub fn stop(&self) {
        self.send(AudioCommand::Stop);
    }

    fn send(&self, command: AudioCommand) {
        match self.tx.try_send(command) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => warn!("audio queue full; dropping command"),
            Err(TrySendError::Disconnected(_)) => warn!("audio worker is not running"),
        }
    }
}

/// Spawn the audio worker thread. Never fails: if the thread cannot start the
/// handle degrades to logged no-ops.
pub fn spawn_audio_worker() -> AudioHandle {
    let (tx, rx) = bounded(32);
    let spawn = std::thread::Builder::new()
        .name("audio-worker".into())
        .spawn(move || run_worker(rx));
    if let Err(err) = spawn {
        warn!("failed to spawn audio worker: {err}");
    }
    AudioHandle { tx }
}

/// How often a looping alert checks whether the chime finished.
const LOOP_POLL: Duration = Duration::from_millis(100);

struct Worker {
    /// Kept alive for the whole process so the device is opened at most once.
    device: Option<MixerDeviceSink>,
    /// The player for the current alert; a new one is created per alert so a
    /// wedged stream can never poison the next alert.
    player: Option<Player>,
    looping: bool,
    sound: Option<PathBuf>,
}

impl Worker {
    fn ensure_device(&mut self) -> Option<&MixerDeviceSink> {
        if self.device.is_none() {
            match DeviceSinkBuilder::open_default_sink() {
                Ok(device) => self.device = Some(device),
                Err(err) => {
                    warn!("no audio output device ({err}); alerts degrade to visual only");
                    return None;
                }
            }
        }
        self.device.as_ref()
    }

    fn play(&mut self) {
        // Dropping the previous player stops its sounds and frees the stream.
        self.player = None;
        let Some(device) = self.ensure_device() else {
            return;
        };
        let player = Player::connect_new(device.mixer());
        if !append_sound(&player, &self.sound) {
            warn!("could not play alert sound");
        }
        self.player = Some(player);
    }

    fn stop(&mut self) {
        self.player = None;
        self.looping = false;
    }

    fn maybe_loop(&mut self) {
        if !self.looping {
            return;
        }
        let Some(player) = &self.player else {
            return;
        };
        if player.empty() {
            append_sound(player, &self.sound);
        }
    }
}

fn run_worker(rx: Receiver<AudioCommand>) {
    let mut worker = Worker {
        device: None,
        player: None,
        looping: false,
        sound: None,
    };
    loop {
        let wake = if worker.looping {
            match rx.recv_timeout(LOOP_POLL) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        };
        match wake {
            Some(AudioCommand::PlayAlert { sound, looping }) => {
                worker.sound = sound;
                worker.looping = looping;
                worker.play();
            }
            Some(AudioCommand::Preview { sound }) => {
                worker.sound = sound;
                worker.looping = false;
                worker.play();
            }
            Some(AudioCommand::Stop) => worker.stop(),
            None => worker.maybe_loop(),
        }
    }
}

/// Append the configured sound file, falling back to the synthesized chime.
fn append_sound(player: &Player, sound: &Option<PathBuf>) -> bool {
    if let Some(path) = sound {
        match File::open(path) {
            Ok(file) => match Decoder::try_from(BufReader::new(file)) {
                Ok(source) => {
                    player.append(source);
                    return true;
                }
                Err(err) => warn!(
                    "cannot decode '{}' ({err}); falling back to chime",
                    path.display()
                ),
            },
            Err(err) => warn!(
                "cannot open '{}' ({err}); falling back to chime",
                path.display()
            ),
        }
    }
    match chime_source() {
        Some(source) => {
            player.append(source);
            true
        }
        None => false,
    }
}

fn chime_source() -> Option<SamplesBuffer> {
    let channels = std::num::NonZeroU16::new(1)?;
    let rate = std::num::NonZeroU32::new(SAMPLE_RATE)?;
    Some(SamplesBuffer::new(channels, rate, synthesized_chime()))
}

/// Generate the default alert chime as mono f32 PCM at [`SAMPLE_RATE`].
///
/// A rising three-note major arpeggio (E5, A5, C#6) with a soft attack/decay
/// envelope and a touch of second harmonic, followed by a short tail of silence.
pub fn synthesized_chime() -> Vec<f32> {
    const NOTES: [(f32, f32); 3] = [(659.25, 0.16), (880.0, 0.16), (1108.73, 0.30)];
    let mut samples: Vec<f32> = Vec::new();
    for (freq, duration) in NOTES {
        let count = (SAMPLE_RATE as f32 * duration) as usize;
        for i in 0..count {
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = envelope(t, duration);
            let tone = (std::f32::consts::TAU * freq * t).sin()
                + 0.25 * (std::f32::consts::TAU * freq * 2.0 * t).sin();
            samples.push(tone * env * 0.22);
        }
        let gap = (SAMPLE_RATE as f32 * 0.05) as usize;
        samples.extend(std::iter::repeat_n(0.0, gap));
    }
    // Half-second of silence so fast repeat playback does not click.
    samples.extend(std::iter::repeat_n(0.0, SAMPLE_RATE as usize / 2));
    samples
}

fn envelope(t: f32, duration: f32) -> f32 {
    const ATTACK: f32 = 0.006;
    const RELEASE: f32 = 0.03;
    if t < ATTACK {
        t / ATTACK
    } else if t > duration - RELEASE {
        ((duration - t) / RELEASE).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chime_is_finite_and_bounded() {
        let samples = synthesized_chime();
        assert!(samples.len() > SAMPLE_RATE as usize, "chime should be > 1s");
        let mut peak = 0.0_f32;
        for sample in &samples {
            assert!(sample.is_finite(), "non-finite sample");
            peak = peak.max(sample.abs());
        }
        assert!(peak > 0.01, "chime must make sound");
        assert!(peak <= 0.5, "chime too loud: {peak}");
        assert_eq!(samples.last().copied(), Some(0.0), "must end silently");
    }

    #[test]
    fn envelope_shape() {
        assert_eq!(envelope(0.0, 1.0), 0.0);
        assert_eq!(envelope(0.5, 1.0), 1.0);
        assert!(envelope(0.995, 1.0) < 0.2);
    }

    #[test]
    fn handle_on_disconnected_worker_is_a_noop() {
        let (tx, rx) = bounded(1);
        drop(rx);
        let handle = AudioHandle { tx };
        handle.stop();
        handle.preview(None);
        handle.play_alert(None, true);
    }

    #[test]
    fn worker_lifecycle_does_not_panic() {
        let handle = spawn_audio_worker();
        handle.stop();
        drop(handle);
    }
}
