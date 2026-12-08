//! Sound operations: one-shots, loops on the music and effects channels and the run's volumes. The
//! runtime queues one-shots and keeps what should play in `run.audio`; the hosts play them.
use super::*;
use crate::audio::{
    AudioChange, AudioState, ChangeKind, Channel, LoopChange, MAX_FADE, VOLUME_CHANNELS,
};
impl Runtime {
    /// Plays the audio asset `asset` once, on the effects, at `volume`, a finite number kept
    /// within 0 and 1.
    pub fn play_sound(&mut self, asset: &str, volume: f64) -> Result<(), String> {
        let asset = self.audio_asset_id(asset)?;
        if !volume.is_finite() {
            return Err("Volume precisa ser um número finito".into());
        }
        self.sounds.push(SoundRequest {
            asset,
            volume: volume.clamp(0.0, 1.0) as f32,
        });
        Ok(())
    }

    /// Plays the audio asset `asset` in a loop on `channel` at `volume` (kept within 0 and 1),
    /// fading in over `fade` seconds (0 to [`MAX_FADE`]), as [`AudioState::play_loop`] does.
    pub fn play_sound_loop(
        &mut self,
        asset: &str,
        channel: Channel,
        volume: f64,
        fade: f64,
    ) -> Result<(), String> {
        let asset = self.audio_asset_id(asset)?;
        let volume = level(volume)?;
        let fade = self::fade(fade)?;
        let change = self
            .run
            .audio
            .play_loop(&asset, channel, volume, fade, self.time)?;
        // A request that changes nothing, as a restarted scene asking for its music again, is
        // not reported.
        if change != LoopChange::Unchanged {
            let started = change == LoopChange::Started;
            let generation = self
                .run
                .audio
                .voice(&asset, channel)
                .map_or(0, |voice| voice.generation);
            self.record_audio(AudioChange {
                kind: ChangeKind::Loop,
                asset: Some(asset),
                channel: match channel {
                    Channel::Music => "music",
                    Channel::Effects => "effects",
                },
                volume,
                fade: if started { fade } else { 0. },
                started,
                generation,
            });
        }
        Ok(())
    }

    /// Stops the loops of the audio asset `asset`, or every loop without one, on `channel`, or
    /// on both channels without one, fading out over `fade` seconds (0 to [`MAX_FADE`]).
    pub fn stop_sounds(
        &mut self,
        asset: Option<&str>,
        channel: Option<Channel>,
        fade: f64,
    ) -> Result<(), String> {
        let asset = asset.map(|id| self.audio_asset_id(id)).transpose()?;
        let (channels, name): (&[Channel], _) = match channel {
            Some(Channel::Music) => (&[Channel::Music], "music"),
            Some(Channel::Effects) => (&[Channel::Effects], "effects"),
            None => (&[Channel::Music, Channel::Effects], "all"),
        };
        let fade = self::fade(fade)?;
        if self
            .run
            .audio
            .stop(asset.as_deref(), channels, fade, self.time)
        {
            self.record_audio(AudioChange {
                kind: ChangeKind::Stop,
                asset,
                channel: name,
                volume: 0.,
                fade,
                started: false,
                generation: 0,
            });
        }
        Ok(())
    }

    /// Sets the volume of `channel` (master, music or effects) to `volume`, kept within 0 and 1.
    pub fn set_volume(&mut self, channel: &str, volume: f64) -> Result<(), String> {
        let channel = volume_channel(channel)?;
        let volume = level(volume)?;
        if self.run.audio.settings.set(channel, volume)? {
            self.record_audio(AudioChange {
                kind: ChangeKind::Volume,
                asset: None,
                channel,
                volume,
                fade: 0.,
                started: false,
                generation: 0,
            });
        }
        Ok(())
    }

    /// What the game keeps playing and its volumes, for the hosts to play.
    pub fn audio(&self) -> &AudioState {
        &self.run.audio
    }

    /// The WAV asset `id` of the project.
    fn audio_asset_id(&self, id: &str) -> Result<Id, String> {
        match self.project.asset(id) {
            None => Err("Asset de áudio não existe".into()),
            Some(asset) if asset.kind != crate::document::AssetKind::Audio => {
                Err("Asset selecionado não é áudio".into())
            }
            Some(asset) => Ok(asset.id.clone()),
        }
    }

    fn record_audio(&mut self, change: AudioChange) {
        if let Some(recording) = &mut self.recording {
            recording.audio.push(change);
        }
    }

    /// The end of a step: when it changed scene, the loops it started that no longer play, as
    /// an effect loop the change ended or a music the next scene replaced, were never heard,
    /// and their starts leave the recording (see `Recording::audio`).
    pub(super) fn settle_audio_changes(&mut self) {
        let (Some(_), Some(recording)) = (self.audio_before_change, &mut self.recording) else {
            return;
        };
        let start = self.audio_step_start.min(recording.audio.len());
        let step = recording.audio.split_off(start);
        let audio = &self.run.audio;
        recording.audio.extend(
            step.into_iter()
                .filter(|change| !change.started || audio.plays(change.generation)),
        );
    }
}

/// A fade in or out, in seconds.
fn fade(fade: f64) -> Result<f64, String> {
    if !fade.is_finite() || !(0.0..=MAX_FADE).contains(&fade) {
        return Err(format!(
            "Transição deve estar entre 0 e {MAX_FADE} segundos"
        ));
    }
    Ok(fade)
}

/// A volume, kept within 0 and 1.
fn level(volume: f64) -> Result<f64, String> {
    if !volume.is_finite() {
        return Err("Volume precisa ser um número finito".into());
    }
    Ok(volume.clamp(0., 1.) + 0.)
}

/// The volume channel `channel` names: master, music or effects.
fn volume_channel(channel: &str) -> Result<&'static str, String> {
    VOLUME_CHANNELS
        .iter()
        .map(|(id, _)| *id)
        .find(|id| *id == channel)
        .ok_or_else(|| "Canal de volume desconhecido; use master/music/effects".into())
}
