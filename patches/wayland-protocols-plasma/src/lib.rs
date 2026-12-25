//! A replacement for the crate `wayland-protocols-plasma` from crates.io.
//!
//! `winit` uses the original crate for one function: the blur behind a transparent window
//! on KDE. Sounder does not use it, but the code of the protocol would be in the program,
//! and its description file has the license LGPL-2.1-or-later. This crate gives `winit` the
//! two types that it needs, made from a file of our own. The interfaces have names that no
//! compositor offers, so `winit` finds no blur and goes on without it.

/// The types that `winit` takes for the blur.
#[cfg(feature = "client")]
pub mod blur {
    /// The client side of the protocol.
    pub mod client {
        /// The object of one window with blur.
        pub mod org_kde_kwin_blur {
            pub use crate::generated::sounder_no_blur::SounderNoBlur as OrgKdeKwinBlur;
        }

        /// The object that makes the blur of a window.
        pub mod org_kde_kwin_blur_manager {
            pub use crate::generated::sounder_no_blur_manager::SounderNoBlurManager as OrgKdeKwinBlurManager;
        }
    }
}

#[cfg(feature = "client")]
#[allow(
    dead_code,
    missing_docs,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unused_imports,
    unused_unsafe,
    unused_variables,
    clippy::all,
    reason = "the code comes from the generator"
)]
mod generated {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("no_blur.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("no_blur.xml");
}
