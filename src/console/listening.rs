//! Listening: what a person hears, not the project.

use crate::controller::Controller;

/// Tell the state of "Dim".
pub(crate) fn say_dim(controller: &Controller) {
    if controller.dim() {
        let level = -controller.monitor_choices().dim_db;
        say!("The output is {level:.0} dB quieter. The meters and the export do not change.");
    } else {
        say!("The output has its full level.");
    }
}
