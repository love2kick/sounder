//! The project files that the system asks Sounder to open.
//!
//! macOS does not start a second program with the file on its command line. It sends an
//! event to the running program, also directly after a start with a double-click. AppKit gives
//! the event to the application delegate. `winit` has its own delegate, which must
//! stay: it finds its state through it. So [`listen`] makes a subclass of the class of this
//! delegate, with one more method and no data, and gives the delegate this class.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// The files that wait for the window.
static WAITING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Give the files that came since the last call.
pub(super) fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *WAITING.lock().unwrap_or_else(PoisonError::into_inner))
}

#[cfg(target_os = "macos")]
pub(super) use macos::{listen, use_command_line};

#[cfg(target_os = "macos")]
mod macos {
    use std::path::PathBuf;
    use std::sync::PoisonError;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, ClassBuilder, ProtocolObject, Sel};
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSApplicationDelegateReply};
    use objc2_foundation::{NSArray, NSDictionary, NSString, NSUserDefaults};

    use super::WAITING;

    /// The method `application:openFiles:` of the delegate.
    extern "C-unwind" fn open_files(
        _this: &AnyObject,
        _method: Sel,
        application: &NSApplication,
        files: &NSArray<NSString>,
    ) {
        let files = files.iter().map(|file| PathBuf::from(file.to_string()));
        WAITING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(files);
        application.replyToOpenOrPrint(NSApplicationDelegateReply::Success);
    }

    /// Tell AppKit to leave the command line alone: it would send an open event for a
    /// file that Sounder opens itself. Call it before the event loop runs.
    pub(in crate::gui) fn use_command_line() {
        let key = NSString::from_str("NSTreatUnknownArgumentsAsOpen");
        let no = NSString::from_str("NO");
        let no: &AnyObject = &no;
        let values = NSDictionary::from_slices(&[&*key], &[no]);
        // SAFETY: the dictionary has a text for a text, which is a value of a property
        // list. The registered values live only in this process.
        unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&values) };
    }

    /// Take the open events of the system. Call it after the event loop of `winit` exists
    /// and before it runs. Without the class, a double-click only starts Sounder.
    pub(in crate::gui) fn listen() {
        if !add_method() {
            tracing::warn!("No open events: a double-click on a project does not open it");
        }
    }

    fn add_method() -> bool {
        let Some(main) = MainThreadMarker::new() else {
            return false;
        };
        let delegate: Option<Retained<ProtocolObject<dyn NSApplicationDelegate>>> =
            NSApplication::sharedApplication(main).delegate();
        let Some(delegate) = delegate else {
            return false;
        };
        let object: &AnyObject = (*delegate).as_ref();
        let name = c"SounderApplicationDelegate";
        // `None`: the class exists already.
        let Some(mut class) = ClassBuilder::new(name, object.class()) else {
            return false;
        };
        // SAFETY: the function has the arguments and the result of the method
        // `application:openFiles:` in `NSApplicationDelegate`.
        unsafe {
            class.add_method(
                sel!(application:openFiles:),
                open_files as extern "C-unwind" fn(_, _, _, _),
            );
        }
        let class = class.register();
        // SAFETY: the new class is a subclass of the class of the object and has no new
        // data. `winit` permits subclasses: it asks with `isKindOfClass:`. Only the main
        // thread uses the delegate.
        unsafe { AnyObject::set_class(object, class) };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_file_comes_once() {
        WAITING.lock().unwrap().push(PathBuf::from("a.sounder"));
        assert_eq!(take(), [PathBuf::from("a.sounder")]);
        assert!(take().is_empty());
    }
}
