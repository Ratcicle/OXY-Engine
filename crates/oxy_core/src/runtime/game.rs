//! Operations about the game as a whole: the game variables, the saved progress, the scene
//! changes, the game pause, the cursor and quitting.
use super::*;
use crate::{
    save::{self, SaveRequest, SaveSlot},
    script::Callback,
    variables::{self, GameVariable, MAX_KEYS, MAX_TEXT},
};
impl Runtime {
    /// The value the game variable `id` holds under `key` ("" for its own value): the last one
    /// written, or the declared one. None for a variable the project lacks.
    pub fn variable(&self, id: &str, key: &str) -> Option<&Value> {
        let declared = variables::get(&self.source, id)?;
        Some(
            self.run
                .variables
                .get(&(id.to_owned(), key.to_owned()))
                .unwrap_or(&declared.value),
        )
    }

    /// Writes `value` to the game variable `id` under `key` ("" for its own value): a value of
    /// the variable's type within the limits of `variables::check_value`, under a key of at
    /// most [`MAX_TEXT`] bytes, one of at most [`MAX_KEYS`] per variable.
    pub fn set_variable(&mut self, id: &str, key: &str, value: Value) -> Result<(), String> {
        let GameVariable {
            id,
            name,
            value: declared,
            ..
        } = variables::get(&self.source, id)
            .ok_or("Variável do jogo não encontrada.")?
            .clone();
        if key.len() > MAX_TEXT {
            return Err(format!("A chave passa de {MAX_TEXT} bytes"));
        }
        if std::mem::discriminant(&value) != std::mem::discriminant(&declared) {
            return Err(format!(
                "Valor incompatível com o tipo da variável {name}: ela guarda {}, e o \
                 valor novo é {}",
                variables::kind(&declared),
                variables::kind(&value)
            ));
        }
        variables::check_value(&value).map_err(|error| format!("Variável {name}: {error}"))?;
        let entry = (id.clone(), key.to_owned());
        // The variable's own value is always there; the limit counts the keys.
        if !entry.1.is_empty() && !self.run.variables.contains_key(&entry) {
            let keys = self
                .run
                .variables
                .range((id.clone(), String::new())..)
                .take_while(|((owner, _), _)| *owner == id)
                .filter(|((_, key), _)| !key.is_empty())
                .count();
            if keys >= MAX_KEYS {
                return Err(format!(
                    "A variável {name} já guarda valores para {MAX_KEYS} chaves, o limite"
                ));
            }
        }
        self.run.variables.insert(entry, value);
        Ok(())
    }

    /// `save.write`: the values of the persistent variables as they are now, keys included,
    /// go to the host, which keeps them; the run reads them back only in a new run.
    pub fn save_progress(&mut self) {
        let persistent: HashSet<&str> = self
            .source
            .variables
            .iter()
            .filter(|v| v.persistent)
            .map(|v| v.id.as_str())
            .collect();
        let values: BTreeMap<(Id, String), Value> = self
            .run
            .variables
            .iter()
            .filter(|((id, _), _)| persistent.contains(id.as_str()))
            .map(|(entry, value)| (entry.clone(), value.clone()))
            .collect();
        self.run.save.apply(SaveRequest::Write(values.clone()));
        self.request_save(SaveRequest::Write(values));
    }

    /// `save.clear`: the persistent variables go back to their declared values, their keys
    /// dropped, and the host deletes the saved progress.
    pub fn clear_progress(&mut self) {
        for variable in self.source.variables.iter().filter(|v| v.persistent) {
            let id = &variable.id;
            self.run.variables.retain(|(owner, _), _| owner != id);
            self.run
                .variables
                .insert((id.clone(), String::new()), variable.value.clone());
        }
        self.run.save.apply(SaveRequest::Clear);
        self.request_save(SaveRequest::Clear);
    }

    /// Whether there is saved progress: the host's, then as `save_progress` and
    /// `clear_progress` left it.
    pub fn has_saved_progress(&self) -> bool {
        self.run.save.exists
    }

    /// `game.quit`: the player closes, the editor test stops, a simulation ends. `object` is
    /// the one whose logic asked; the recording keeps the first.
    pub fn quit_game(&mut self, object: &str) {
        self.quit_requested = true;
        if let Some(recording) = &mut self.recording {
            recording.quit.get_or_insert_with(|| object.to_owned());
        }
    }

    /// A scene change logic asked for: `change_scene`, keeping what the step asked to play only up
    /// to its first change. A sound played right before the first change of the step is heard;
    /// those of a scene that starts and ends within the step are not, nor its effect loops, which
    /// the change ended.
    pub fn change_scene_from_logic(&mut self, scene: &str) -> Result<(), String> {
        self.change_scene(scene)?;
        match self.sounds_before_change {
            Some(kept) => self.sounds.truncate(kept),
            None => self.sounds_before_change = Some(self.sounds.len()),
        }
        if let Some(recording) = &mut self.recording {
            match self.audio_before_change {
                Some(kept) => {
                    let mut index = 0;
                    recording.audio.retain(|change| {
                        index += 1;
                        index <= kept || change.lasts()
                    });
                }
                None => self.audio_before_change = Some(recording.audio.len()),
            }
        }
        Ok(())
    }

    /// The values the game variables hold now, by the variable's name, or "name · key" for the
    /// value of a key: at most `limit`, the variables' own values first and then the keys', each
    /// group in label order, with how many were left out.
    pub fn variable_values(&self, limit: usize) -> (BTreeMap<String, Value>, usize) {
        variables::labeled(&self.source, &self.run.variables, limit)
    }

    /// The saved progress as the run sees it: what the host gave it, then what
    /// `save_progress` and `clear_progress` made of it.
    pub fn save_slot(&self) -> &SaveSlot {
        &self.run.save
    }

    /// Whether the game paused itself (`game.pause`, or Esc in a scene with a pause menu): the
    /// world stands still while input events, interface clicks and logic go on. The host's own
    /// pause is `paused`; the two are kept apart, and either may come first.
    pub fn game_paused(&self) -> bool {
        self.game_paused
    }

    /// The game clock: `time` less the seconds spent in the game pause. Timers, `time.now`,
    /// on_step and the characters' timing windows run on it, so it stands still in the pause.
    pub fn game_time(&self) -> f64 {
        self.time - self.run.paused_for
    }

    /// Starts or ends the game pause; false when it already was so, or the run stopped. A
    /// change calls on_pause in the running scene, whatever caused it. The shown
    /// poses settle on the last step, and what logic asked of the characters during the pause
    /// (movement, jumps, slides) is dropped as it ends.
    pub fn set_game_paused(&mut self, paused: bool) -> bool {
        if self.stopped || self.game_paused == paused {
            return false;
        }
        self.game_paused = paused;
        self.characters.settle();
        self.cameras.settle();
        if !paused {
            self.characters.forget_requests();
        }
        if let Some(recording) = &mut self.recording {
            recording.pauses.push(paused);
        }
        if self.hears(Callback::Pause) {
            self.emit(RuntimeEvent::Pause(paused));
        }
        true
    }

    pub fn toggle_game_pause(&mut self) {
        self.set_game_paused(!self.game_paused);
    }

    /// Whether the running scene has a pause menu, a script that hears on_pause:
    /// Esc then pauses the game rather than the host.
    pub fn has_pause_menu(&self) -> bool {
        self.hears(Callback::Pause)
    }

    /// Whether logic showed the cursor (`game.show_cursor`): the host leaves the mouse
    /// free and visible while the game runs on, and mouse look turns no camera. Hiding it gives
    /// the mouse back to the camera; a scene starts with it hidden.
    pub fn cursor_shown(&self) -> bool {
        self.cursor_shown
    }

    /// Shows or hides the cursor. Look already on its way is dropped as the cursor
    /// shows, so the view stays where it was.
    pub fn set_cursor_shown(&mut self, shown: bool) {
        if shown && !self.cursor_shown {
            self.pending_look = [0.; 2];
        }
        self.cursor_shown = shown;
    }

    /// Whether mouse look stands still: in the game pause and with the cursor shown.
    pub(super) fn look_held(&self) -> bool {
        self.game_paused || self.cursor_shown
    }

    /// Where between the last two steps the world is shown: in the game pause, at the last.
    pub(super) fn presentation_alpha(&self) -> f32 {
        if self.game_paused {
            1.
        } else {
            (self.accumulator / FIXED_DT).clamp(0., 1.)
        }
    }

    /// Starts the persistent variables at the values `slot` holds, before the scene start
    /// logic. A value the project's variables do not take is skipped with a log line, and the
    /// variable keeps its initial value.
    pub(super) fn load_save(&mut self, slot: SaveSlot) {
        let mut keys: HashMap<Id, usize> = HashMap::new();
        for ((id, key), value) in &slot.values {
            let checked = save::check(&self.source, id, key, value).and_then(|variable| {
                let count = keys.entry(id.clone()).or_default();
                if key.is_empty() {
                    return Ok(());
                }
                if *count == MAX_KEYS {
                    return Err(format!(
                        "a variável {} já guarda valores para {MAX_KEYS} chaves, o limite",
                        variable.name
                    ));
                }
                *count += 1;
                Ok(())
            });
            match checked {
                Ok(()) => {
                    self.run
                        .variables
                        .insert((id.clone(), key.clone()), value.clone());
                }
                Err(reason) => self.log(format!("Progresso salvo ignorado: {reason}")),
            }
        }
        self.run.save = slot;
    }

    /// Queues `request` for the host. A host that leaves many queued gets them folded into the
    /// same outcome: the last clear and the last write after it.
    fn request_save(&mut self, request: SaveRequest) {
        self.save_requests.push(request);
        if self.save_requests.len() > MAX_SAVE_REQUESTS {
            let clear = self
                .save_requests
                .iter()
                .rposition(|r| *r == SaveRequest::Clear);
            let write = self
                .save_requests
                .iter()
                .rposition(|r| matches!(r, SaveRequest::Write(_)))
                .filter(|&write| clear.is_none_or(|clear| write > clear));
            let kept: Vec<usize> = [clear, write].into_iter().flatten().collect();
            let mut index = 0;
            self.save_requests.retain(|_| {
                index += 1;
                kept.contains(&(index - 1))
            });
        }
    }
}
