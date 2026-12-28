//! The rendered files of a track go on an audio track.

use std::path::{Path, PathBuf};

use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{SlotClip, SlotModel, TrackModel};

use super::{RenderJob, RenderMode, channel_lanes, is_channel_lane};
use crate::controller::{Controller, NoticeKind, RenderRegion};
use crate::importer::ImportKind;
use crate::project_io::EXPORT_RATE;

impl RenderRegion {
    /// Give the region in its own file: its frames start at 0.
    fn in_own_file(&self) -> Self {
        Self {
            from: 0,
            to: self.to - self.from,
            end: self.end - self.from,
            ..self.clone()
        }
    }
}

impl Controller {
    /// Put the rendered files of `job` on a new audio track.
    pub(super) fn place_render(&mut self, job: &RenderJob) -> Result<(), String> {
        let source = self
            .project
            .track(job.source)
            .ok_or("The rendered track is gone.")?
            .clone();
        let index = self
            .project
            .track_index(job.source)
            .ok_or("The rendered track is gone.")?;
        if let Some(label) = job.label {
            self.checkpoint(label, None);
        }
        let id = match job.mode {
            RenderMode::Range(bounce) => {
                let end = self.region_end(job).unwrap_or(bounce.end);
                self.put_bounce_track(&source, index, &bounce, end)
            }
            _ => self.put_render_track(&source, index, job.mode),
        };
        self.rebuild_graph();
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        // A freeze gives one short file for each clip (D94): the clips load
        // into memory like a normal sample. A bounce gives one clip.
        let own_files: Vec<(PathBuf, RenderRegion)> = job
            .regions
            .iter()
            .filter_map(|r| Some((r.file.clone()?, r.in_own_file())))
            .collect();
        if !own_files.is_empty() && own_files.len() == job.regions.len() {
            for (file, region) in own_files {
                self.mix.importing += 1;
                self.importer.start(
                    file,
                    ImportKind::Render {
                        track: id,
                        slot: None,
                        regions: vec![region],
                    },
                    rate,
                );
            }
        } else if let Some(file) = &job.file {
            self.mix.importing += 1;
            self.importer.start(
                file.clone(),
                ImportKind::Render {
                    track: id,
                    slot: None,
                    regions: job.regions.clone(),
                },
                rate,
            );
        }
        for (scene, file) in &job.slots {
            let Some(template) = source.slots.get(*scene).cloned().flatten() else {
                continue;
            };
            let looped = match &template.clip {
                SlotClip::Midi(clip) => clip.looped,
                SlotClip::Audio(audio) => audio.clip.params.looped,
            };
            self.mix.importing += 1;
            self.importer.start(
                file.clone(),
                ImportKind::Render {
                    track: id,
                    slot: Some((
                        *scene,
                        looped,
                        crate::importer::SlotTemplate(Box::new(template)),
                    )),
                    regions: Vec::new(),
                },
                rate,
            );
        }
        let what = if job.slots.is_empty() {
            String::new()
        } else {
            format!(" and {} session clips", job.slots.len())
        };
        self.notice(
            NoticeKind::Info,
            format!("{}: {}{what}.", job.mode.label(), source.name),
        );
        Ok(())
    }

    /// Give the tick where the audio of the render ends, with its tail.
    fn region_end(&self, job: &RenderJob) -> Option<f64> {
        let region = job.regions.last()?;
        let rate = f64::from(self.sample_rate().unwrap_or(EXPORT_RATE));
        let map = self.tempo_timeline(rate);
        let start = map.ticks_to_samples(region.start);
        Some(map.samples_to_ticks(start + (region.end - region.from) as f64))
    }

    /// Put a rendered file onto the audio track `track` with no undo step:
    /// the render made the step. `slot` is the scene index, the loop and the
    /// MIDI slot that the audio replaces, or `None` for the timeline.
    pub(in crate::controller) fn place_rendered_audio(
        &mut self,
        track: TrackId,
        slot: Option<(usize, bool, SlotModel)>,
        regions: &[RenderRegion],
        file: PathBuf,
        clip: sounder_model::ClipModel,
        frames: u64,
    ) {
        self.render_import_done();
        if self.project.track(track).is_none_or(TrackModel::is_midi) {
            // The user took the render back before its audio came.
            return;
        }
        let name = crate::controller::file_name(&file);
        match slot {
            None if !regions.is_empty() => {
                self.place_render_regions(track, regions, &file, &clip, frames);
            }
            None => {
                let params = sounder_model::ClipParams::full(frames, 0.0, clip.sample_rate as f32);
                let clip_id = self.project.new_clip_id();
                self.project.insert_clip(
                    track,
                    sounder_model::TimelineClip {
                        id: clip_id,
                        name,
                        file: Some(file),
                        content: sounder_model::TimelineContent::Audio(
                            sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
                                params,
                                ..clip
                            }),
                        ),
                        color: None,
                        envelopes: Vec::new(),
                    },
                );
            }
            Some((scene, looped, template)) => {
                let params = sounder_model::ClipParams {
                    looped,
                    ..sounder_model::ClipParams::full(frames, 0.0, clip.sample_rate as f32)
                };
                let audio = sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
                    params,
                    ..clip
                });
                let slot = SlotModel {
                    file: Some(file),
                    clip: SlotClip::Audio(audio),
                    envelopes: template
                        .envelopes
                        .into_iter()
                        .filter(|lane| is_channel_lane(lane.target))
                        .collect(),
                    ..template
                };
                let _ = self.project.set_slot(track, scene, Some(slot));
            }
        }
        self.rebuild_graph();
    }

    /// Put one audio clip for each MIDI clip place of a render onto track
    /// `track`: the clip from its start, then the tail of the instrument and
    /// the effects until it falls under [`TAIL_LEVEL`] or the next place
    /// starts. The bars without clips get no audio, so no silence plays.
    fn place_render_regions(
        &mut self,
        track: TrackId,
        regions: &[RenderRegion],
        file: &Path,
        clip: &sounder_model::ClipModel,
        frames: u64,
    ) {
        let rate = clip.sample_rate;
        for region in regions {
            let start = region.from.min(frames);
            let source_end = region.end.max(region.to).min(frames);
            if source_end <= start {
                continue;
            }
            let params = sounder_model::ClipParams {
                source_start: start,
                source_end,
                fade_in: 0,
                fade_out: region.fade_out,
                ..sounder_model::ClipParams::full(frames, region.start, rate as f32)
            };
            let clip_id = self.project.new_clip_id();
            self.project.insert_clip(
                track,
                sounder_model::TimelineClip {
                    id: clip_id,
                    name: region.name.clone(),
                    file: Some(file.to_path_buf()),
                    content: sounder_model::TimelineContent::Audio(
                        sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
                            params,
                            ..clip.clone()
                        }),
                    ),
                    color: region.color,
                    envelopes: Vec::new(),
                },
            );
        }
    }

    /// Make the audio track for a render of `source` (at `index` in the track
    /// list) and put it in its place. Give its ID. The caller makes the undo step.
    pub(super) fn put_render_track(
        &mut self,
        source: &TrackModel,
        index: usize,
        mode: RenderMode,
    ) -> TrackId {
        let id = self.project.add_track(match mode {
            RenderMode::Freeze | RenderMode::Flatten => source.name.clone(),
            RenderMode::Bounce | RenderMode::Range(_) => format!("{} (bounce)", source.name),
        });
        if let Some(track) = self.project.track_mut(id) {
            track.color = source.color;
            track.routing.output = source.routing.output;
            track.routing.crossfade = source.routing.crossfade;
            if matches!(mode, RenderMode::Freeze | RenderMode::Flatten) {
                track.channel = source.channel;
                track.sends.clone_from(&source.sends);
                // The render is before the fader: the mixer automation stays.
                track.automation = channel_lanes(&source.automation);
                track.lanes_folded = source.lanes_folded;
                // The audio slots stay. The MIDI slots get their renders.
                track.slots = source
                    .slots
                    .iter()
                    .map(|slot| {
                        slot.clone()
                            .filter(|s| matches!(s.clip, SlotClip::Audio(_)))
                    })
                    .collect();
            }
        }
        match mode {
            RenderMode::Bounce | RenderMode::Range(_) => {
                // The copy of a group goes after its tracks.
                let place = self.project.block_end(source.id).unwrap_or(index + 1);
                self.project.move_track(id, place);
                if let Some(channel) = self.project.channel_mut(ChannelTarget::Track(source.id)) {
                    channel.mute = true;
                }
            }
            RenderMode::Freeze | RenderMode::Flatten => {
                // The new track takes the ID and the place of the source, so
                // the side-chains and audio inputs from the source stay.
                if let Some(mut track) = self.project.remove_track(id) {
                    track.id = source.id;
                    self.project.replace_track(track);
                }
                if mode == RenderMode::Freeze {
                    self.project.set_frozen_original(source.clone());
                }
                return source.id;
            }
        }
        id
    }
}
