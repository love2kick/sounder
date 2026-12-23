//! The window of a CLAP plugin: the calls of the CLAP `gui` extension in the
//! order of its specification.
//!
//! Most plugins have only an embedded window: Sounder makes a
//! [`ParentWindow`] and the plugin puts its window into it. A plugin that has
//! only a floating window makes the full window itself.
//!
//! All functions run on the main thread of the plugin and do not wait.

use std::ffi::CString;
use std::time::{Duration, Instant};

use clack_extensions::gui::{
    AspectRatioStrategy, GuiApiType, GuiConfiguration, GuiSize, PluginGui, Window as ClapWindow,
};
use clack_host::prelude::*;

use crate::PluginError;
use crate::host::{SounderHost, extensions};
use crate::window::{
    Desktop, ParentWindow, ResizeRule, WindowEvent, WindowSpec, WindowSystem, checked_size,
};

/// The size of a window whose plugin tells none.
const DEFAULT_SIZE: GuiSize = GuiSize {
    width: 640,
    height: 480,
};

/// The time without a new size after which the window takes the size that the
/// plugin chose. A drag of the window edge is over then.
const SETTLE_TIME: Duration = Duration::from_millis(200);

/// What the host needs to open a window.
#[derive(Debug, Clone)]
pub(crate) struct WindowRequest<'a> {
    pub(crate) title: &'a str,
    pub(crate) desktop: &'a Desktop,
    /// The place of the last window of this plugin.
    pub(crate) place: Option<(i32, i32)>,
}

/// What happened in a plugin window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WindowNews {
    /// The user closed the window.
    pub(crate) closed: bool,
    /// The user pressed Space for the transport of Sounder.
    pub(crate) space: bool,
}

/// The open window of a CLAP plugin.
pub(crate) struct ClapWindowState {
    gui: PluginGui,
    /// The window of Sounder around the plugin, or `None` for a floating window.
    parent: Option<ParentWindow>,
    /// The size that the plugin has.
    size: GuiSize,
    resizable: bool,
    /// The size that the window must take, and when.
    settle: Option<(Instant, GuiSize)>,
}

/// Give the window configuration that the plugin supports on this system: an
/// embedded window first, else a floating one. On the systems where Sounder
/// makes no window for a plugin yet, a floating window comes first.
fn configuration(
    instance: &mut PluginInstance<SounderHost>,
) -> Option<(PluginGui, GuiConfiguration<'static>)> {
    let gui = extensions(instance)?.gui?;
    let api_type = GuiApiType::default_for_current_platform()?;
    let handle = instance.plugin_handle();
    let floating_first = !cfg!(target_os = "linux");
    [floating_first, !floating_first]
        .map(|is_floating| GuiConfiguration {
            api_type,
            is_floating,
        })
        .into_iter()
        .find(|config| gui.is_api_supported(&handle, *config))
        .map(|config| (gui, config))
}

/// Tell if the plugin has a window that Sounder can open.
pub(crate) fn has_window(instance: &mut PluginInstance<SounderHost>) -> bool {
    configuration(instance).is_some()
}

/// Open the window of a plugin.
pub(crate) fn open(
    instance: &mut PluginInstance<SounderHost>,
    request: &WindowRequest<'_>,
) -> Result<ClapWindowState, PluginError> {
    let (gui, config) = configuration(instance).ok_or(PluginError::NoWindow)?;
    // The connection comes first: without a desktop the plugin makes nothing.
    // A plugin with a floating window makes its own.
    let system = (!config.is_floating)
        .then(|| WindowSystem::connect(request.desktop))
        .transpose()?;
    let handle = instance.plugin_handle();
    let failed = |error: &dyn std::fmt::Display| PluginError::Window(error.to_string());
    gui.create(&handle, config).map_err(|e| failed(&e))?;
    let opened = match system {
        Some(system) => open_embedded(&gui, &handle, system, request),
        None => open_floating(&gui, &handle, request),
    };
    // The plugin made its part already: it must free it.
    opened.inspect_err(|_| gui.destroy(&handle))
}

fn open_floating(
    gui: &PluginGui,
    handle: &PluginMainThreadHandle<'_>,
    request: &WindowRequest<'_>,
) -> Result<ClapWindowState, PluginError> {
    if let Some(main) = request.desktop.main_window {
        let main = ClapWindow::from_x11_handle(main.into());
        // SAFETY: the main window of Sounder lives longer than its plugins. A
        // plugin that does not support it says so: the window then has its own place.
        let _ = unsafe { gui.set_transient(handle, main) };
    }
    if let Ok(title) = CString::new(request.title) {
        gui.suggest_title(handle, &title);
    }
    gui.show(handle)
        .map_err(|e| PluginError::Window(e.to_string()))?;
    Ok(ClapWindowState {
        gui: *gui,
        parent: None,
        size: DEFAULT_SIZE,
        resizable: false,
        settle: None,
    })
}

fn open_embedded(
    gui: &PluginGui,
    handle: &PluginMainThreadHandle<'_>,
    system: WindowSystem,
    request: &WindowRequest<'_>,
) -> Result<ClapWindowState, PluginError> {
    // A plugin that reads the scale of the desktop itself refuses the call.
    let _ = gui.set_scale(handle, system.scale());
    let resizable = gui.can_resize(handle);
    let size = gui.get_size(handle).unwrap_or(DEFAULT_SIZE);
    let mut parent = system.open(&WindowSpec {
        title: request.title,
        size: (size.width, size.height),
        resize: resize_rule(gui, handle, resizable),
        main_window: request.desktop.main_window,
        place: request.place,
    })?;
    // SAFETY: the window lives until `close`, and `close` destroys the window
    // of the plugin first. The host closes each window before it drops a record.
    unsafe { gui.set_parent(handle, ClapWindow::from_x11_handle(parent.id().into())) }
        .map_err(|e| PluginError::Window(e.to_string()))?;
    // Some plugins know their size only inside the parent.
    let shown = gui.get_size(handle).unwrap_or(size);
    if shown != size {
        parent.set_size((shown.width, shown.height));
    }
    parent.show();
    if let Err(error) = gui.show(handle) {
        // Some plugins show with the parent and answer "no" here.
        tracing::debug!(%error, "A plugin did not show its window itself");
    }
    Ok(ClapWindowState {
        gui: *gui,
        parent: Some(parent),
        size: shown,
        resizable,
        settle: None,
    })
}

/// Give the way in which the user can change the size of the window.
fn resize_rule(
    gui: &PluginGui,
    handle: &PluginMainThreadHandle<'_>,
    resizable: bool,
) -> ResizeRule {
    if !resizable {
        return ResizeRule::Fixed;
    }
    match gui.get_resize_hints(handle).map(|hints| hints.strategy) {
        Some(AspectRatioStrategy::Preserve { width, height }) => ResizeRule::Ratio(width, height),
        Some(AspectRatioStrategy::Disregard) | None => ResizeRule::Free,
    }
}

impl ClapWindowState {
    /// Bring the window to the front.
    pub(crate) fn activate(&self, instance: &mut PluginInstance<SounderHost>) {
        match &self.parent {
            Some(parent) => parent.activate(),
            None => {
                // A floating window shows again. An error means that it shows already.
                let _ = self.gui.show(&instance.plugin_handle());
            }
        }
    }

    /// Give the window the size that the plugin asked for.
    pub(crate) fn resize(&mut self, size: GuiSize) {
        if let Some(parent) = &mut self.parent {
            let (width, height) = checked_size((size.width, size.height));
            parent.set_size((width, height));
            self.size = GuiSize { width, height };
            self.settle = None;
        }
    }

    /// Handle the events of the window.
    pub(crate) fn poll(&mut self, instance: &mut PluginInstance<SounderHost>) -> WindowNews {
        let mut news = WindowNews::default();
        let Some(parent) = &mut self.parent else {
            return news;
        };
        for event in parent.events() {
            match event {
                WindowEvent::Close => news.closed = true,
                WindowEvent::Space => news.space = true,
                WindowEvent::Resized(width, height) => {
                    let size = GuiSize { width, height };
                    if !self.resizable || size == self.size {
                        continue;
                    }
                    let handle = instance.plugin_handle();
                    let fit = self.gui.adjust_size(&handle, size).unwrap_or(size);
                    if fit != self.size && self.gui.set_size(&handle, fit).is_ok() {
                        self.size = fit;
                    }
                    self.settle =
                        (self.size != size).then(|| (Instant::now() + SETTLE_TIME, self.size));
                }
            }
        }
        if let Some((_, size)) = self.settle.take_if(|(at, _)| *at <= Instant::now()) {
            parent.set_size((size.width, size.height));
        }
        news
    }

    /// Close the window. Give its place on the screen.
    pub(crate) fn close(self, instance: &mut PluginInstance<SounderHost>) -> Option<(i32, i32)> {
        let place = self.parent.as_ref().and_then(ParentWindow::place);
        // The plugin lets its window go first, then `self.parent` closes.
        self.gui.destroy(&instance.plugin_handle());
        place
    }
}
