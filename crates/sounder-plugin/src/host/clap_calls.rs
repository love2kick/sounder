//! The calls of the host to a CLAP plugin on the main thread: parameters, state, ports, timers
//! and wishes.

use std::io::Cursor;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use clack_extensions::audio_ports::AudioPortInfoBuffer;
use clack_extensions::params::{ParamInfoBuffer, ParamInfoFlags, PluginParams};
#[cfg(target_os = "linux")]
use clack_extensions::posix_fd::FdFlags;
use clack_extensions::timer::TimerId;
use clack_host::events::Pckn;
use clack_host::events::event_types::ParamValueEvent;
use clack_host::prelude::*;
use sounder_model::PluginParam;
use sounder_synths::live_step::PluginLiveStep;

use super::clap_handlers::{Extensions, MainState, SharedState, SounderHost};
use crate::PluginError;
use crate::clap_gui::ClapWindowState;
use crate::processor::{BLOCK_FRAMES, Role};
use crate::window::WindowNews;

/// In this time after its activation, a plugin only reports the latency that it
/// has from the start (see [`takes_restart`]).
const START_TIME: Duration = Duration::from_secs(2);

/// The largest number of steps of a parameter whose step names the host reads.
const MAX_STEP_NAMES: f64 = 32.0;

pub(crate) fn extensions(instance: &PluginInstance<SounderHost>) -> Option<Extensions> {
    instance.access_shared_handler(SharedState::extensions)
}

/// Read the parameter list of a plugin.
pub(super) fn read_params(instance: &mut PluginInstance<SounderHost>) -> Vec<PluginParam> {
    let Some(params) = extensions(instance).and_then(|e| e.params) else {
        return Vec::new();
    };
    let handle = instance.plugin_handle();
    let mut buffer = ParamInfoBuffer::new();
    let mut text = [0_u8; 64];
    (0..params.count(&handle))
        .filter_map(|index| {
            let info = params.get_info(&handle, index, &mut buffer)?;
            if info.flags.contains(ParamInfoFlags::IS_HIDDEN) {
                return None;
            }
            let stepped = info.flags.contains(ParamInfoFlags::IS_STEPPED);
            // The step names of a short stepped list, for the menus of the device panel.
            let steps = if stepped && info.min_value == 0.0 && info.max_value <= MAX_STEP_NAMES {
                (0..=info.max_value as u32)
                    .map(|step| {
                        params
                            .value_to_text(&handle, info.id, f64::from(step), &mut text)
                            .ok()
                            .map(|bytes| {
                                String::from_utf8_lossy(bytes)
                                    .trim_end_matches('\0')
                                    .to_owned()
                            })
                    })
                    .collect::<Option<Vec<String>>>()
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            // The unit is the text after the number of the default value.
            let unit = if stepped {
                String::new()
            } else {
                params
                    .value_to_text(&handle, info.id, info.default_value, &mut text)
                    .map(|bytes| unit_of(&String::from_utf8_lossy(bytes)))
                    .unwrap_or_default()
            };
            Some(PluginParam {
                id: info.id.get(),
                name: c_text(info.name),
                min: info.min_value as f32,
                max: info.max_value as f32,
                default: info.default_value as f32,
                stepped,
                steps,
                unit,
                module: c_text(info.module),
            })
        })
        .collect()
}

/// Give the text of a C string buffer without the zero bytes at the end.
fn c_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches('\0')
        .to_owned()
}

/// Give the unit in the display text of a value: the text after the number,
/// for example `Hz` in `440 Hz` or `ms` in `12.5ms`. Empty if there is no number
/// at the start or no text after it.
pub(crate) fn unit_of(text: &str) -> String {
    let text = text.trim_end_matches('\0').trim();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | ',')))
        .unwrap_or(text.len());
    if end == 0 {
        return String::new();
    }
    text[end..].trim().to_owned()
}

pub(super) fn param_value(instance: &mut PluginInstance<SounderHost>, id: u32) -> Option<f32> {
    exact_value(instance, id).map(|v| v as f32)
}

pub(super) fn exact_value(instance: &mut PluginInstance<SounderHost>, id: u32) -> Option<f64> {
    let params = extensions(instance)?.params?;
    let id = ClapId::from_raw(id)?;
    params.get_value(&instance.plugin_handle(), id)
}

pub(super) fn save_state(instance: &mut PluginInstance<SounderHost>) -> Option<Vec<u8>> {
    let state = extensions(instance)?.state?;
    let mut bytes = Vec::new();
    state.save(&instance.plugin_handle(), &mut bytes).ok()?;
    Some(bytes)
}

pub(super) fn load_state(instance: &mut PluginInstance<SounderHost>, bytes: &[u8]) {
    if let Some(state) = extensions(instance).and_then(|e| e.state) {
        let mut reader = Cursor::new(bytes);
        if let Err(error) = state.load(&instance.plugin_handle(), &mut reader) {
            tracing::warn!(%error, "A plugin did not load its saved state");
        }
    }
}

/// Give the parameters `values` (index in `params` and value) to an instance
/// that is not active.
pub(super) fn flush_values(
    instance: &mut PluginInstance<SounderHost>,
    params_ext: PluginParams,
    params: &[PluginParam],
    values: &[(usize, f32)],
) -> Result<(), PluginError> {
    let mut events = EventBuffer::with_capacity(values.len());
    for (index, value) in values {
        if let Some(id) = params.get(*index).and_then(|p| ClapId::from_raw(p.id)) {
            events.push(&ParamValueEvent::new(
                0,
                id,
                Pckn::match_all(),
                f64::from(*value),
            ));
        }
    }
    let mut reports = EventBuffer::new();
    let mut handle = instance
        .inactive_plugin_handle()
        .ok_or_else(|| PluginError::Load("the plugin is active".into()))?;
    params_ext.flush(
        &mut handle,
        &InputEvents::from_buffer(&events),
        &mut OutputEvents::from_buffer(&mut reports),
    );
    Ok(())
}

/// Give the channel counts of the main audio ports: (input, output).
pub(super) fn audio_channels(
    instance: &mut PluginInstance<SounderHost>,
    role: Role,
) -> (usize, usize) {
    let default = match role {
        Role::Effect => (2, 2),
        Role::Instrument => (0, 2),
    };
    let Some(ports) = extensions(instance).and_then(|e| e.audio_ports) else {
        return default;
    };
    let handle = instance.plugin_handle();
    let mut buffer = AudioPortInfoBuffer::default();
    let mut channels = |is_input: bool| {
        if ports.count(&handle, is_input) == 0 {
            return 0;
        }
        ports
            .get(&handle, 0, is_input, &mut buffer)
            .map_or(2, |info| (info.channel_count as usize).clamp(1, 2))
    };
    // An instrument with an input port gets the audio input of its track.
    (channels(true), channels(false).max(1))
}

/// Do the main thread work of a CLAP plugin: its callback, its timers, its
/// file descriptors and the events and wishes of its window.
pub(super) fn service_clap(
    instance: &mut PluginInstance<SounderHost>,
    window: &mut Option<Box<ClapWindowState>>,
) -> WindowNews {
    if instance.access_shared_handler(|s| s.callback.swap(false, Ordering::AcqRel)) {
        instance.call_on_main_thread_callback();
    }
    run_timers(instance);
    #[cfg(target_os = "linux")]
    run_fds(instance);

    let Some(window) = window else {
        return WindowNews::default();
    };
    let (closed, size, show) = instance.access_shared_handler(|s| {
        (
            s.gui_closed.swap(false, Ordering::AcqRel),
            s.gui_size.swap(0, Ordering::AcqRel),
            s.gui_show.swap(false, Ordering::AcqRel),
        )
    });
    if size != 0 {
        window.resize(((size >> 32) as u32, size as u32));
    }
    if show {
        window.activate(instance);
    }
    let mut news = window.poll(instance);
    news.closed |= closed;
    news
}

/// Tell if a plugin asked for a restart and needs it. `age` is the time since
/// its activation, and `latency` the latency of its processor.
///
/// Many plugins set their latency in the activation and report it as a change a
/// moment later, on the main thread. The graph has this latency already. A
/// restart makes a new instance that asks again: the plugin would start
/// again without an end, and its window would never stay open.
pub(super) fn takes_restart(
    instance: &mut PluginInstance<SounderHost>,
    age: Duration,
    latency: u32,
) -> bool {
    let (any, main) = instance.access_shared_handler(|s| {
        (
            s.restart.swap(false, Ordering::AcqRel),
            s.restart_main.swap(false, Ordering::AcqRel),
        )
    });
    any || main && is_new_latency(age, clap_latency(instance), latency)
}

/// Tell if a report of the plugin latency `now` needs a new graph, for a plugin
/// that runs since `age` in a processor with the latency `latency`.
pub(super) fn is_new_latency(age: Duration, now: u32, latency: u32) -> bool {
    age > START_TIME || now + BLOCK_FRAMES as u32 != latency
}

/// Give the latency of an active CLAP plugin in frames.
pub(super) fn clap_latency(instance: &mut PluginInstance<SounderHost>) -> u32 {
    extensions(instance)
        .and_then(|e| e.latency)
        .map_or(0, |latency| latency.get(&instance.plugin_handle()))
}

/// Give the live step of a Sounder synth, if it plays one.
pub(super) fn clap_live_step(instance: &PluginInstance<SounderHost>) -> Option<usize> {
    let extension = extensions(instance)?.live_step?;
    let plugin = instance.plugin_shared_handle();
    let table = plugin.use_extension(extension.raw());
    // SAFETY: the instance lives here, and the table is the one that it gave.
    unsafe { PluginLiveStep::read(table, plugin.as_raw_ptr()) }
}

fn run_timers(instance: &mut PluginInstance<SounderHost>) {
    let Some(timer) = extensions(instance).and_then(|e| e.timer) else {
        return;
    };
    let now = Instant::now();
    for id in instance.access_handler(|main: &MainState| main.run_loop.due_timers(now)) {
        // The call before can remove this timer.
        if instance.access_handler(|main: &MainState| main.run_loop.has_timer(id)) {
            timer.on_timer(&instance.plugin_handle(), TimerId(id));
        }
    }
}

#[cfg(target_os = "linux")]
fn run_fds(instance: &mut PluginInstance<SounderHost>) {
    let Some(posix_fd) = extensions(instance).and_then(|e| e.posix_fd) else {
        return;
    };
    for (fd, events) in instance.access_handler(|main: &MainState| main.run_loop.ready_fds()) {
        // The call before can remove this descriptor.
        if instance.access_handler(|main: &MainState| main.run_loop.has_fd(fd)) {
            let mut flags = FdFlags::empty();
            flags.set(FdFlags::READ, events.read);
            flags.set(FdFlags::WRITE, events.write);
            flags.set(FdFlags::ERROR, events.error);
            posix_fd.on_fd(&instance.plugin_handle(), fd, flags);
        }
    }
}
