//! Routing: groups, outputs, inputs, side-chains and the renders of tracks.

use crate::controller::Controller;

/// Read a tap name (see [`sounder_model::Tap::parse`]). No name gives "Post mixer".
pub(super) fn parse_tap(value: Option<&str>) -> Result<sounder_model::Tap, String> {
    value.map_or(Ok(sounder_model::Tap::PostMixer), |text| {
        sounder_model::Tap::parse(text)
            .ok_or_else(|| format!("Use pre, post or mixer, not \"{text}\"."))
    })
}

/// Print the routing of each track: group, output, input, delay, crossfader
/// side and the side-chains of its devices.
pub(crate) fn print_routing(controller: &Controller) {
    let project = controller.project();
    for track in project.tracks() {
        let routing = &track.routing;
        let output = routing
            .output
            .and_then(|id| project.track(id))
            .map_or_else(|| "master".to_owned(), |t| format!("{} {}", t.id, t.name));
        let mut line = format!(
            "{}{} {}{} -> {output}",
            "  ".repeat(project.group_depth(track.id)),
            track.id,
            track.name,
            if routing.group { " [group]" } else { "" },
        );
        if let Some(input) = routing.audio_input {
            line.push_str(&format!(", input {} ({})", input.track, input.tap.label()));
        }
        if routing.delay_ms != 0.0 {
            line.push_str(&format!(", delay {:+.1} ms", routing.delay_ms));
        }
        if routing.crossfade != sounder_model::Crossfade::None {
            line.push_str(&format!(", crossfader {}", routing.crossfade.label()));
        }
        for device in track.devices.iter().filter(|d| d.sidechain.is_some()) {
            if let Some(side) = device.sidechain {
                line.push_str(&format!(
                    ", {} {} side-chain from {} ({})",
                    device.id,
                    device.name(),
                    side.track,
                    side.tap.label()
                ));
            }
        }
        say!("{line}");
    }
    say!("Crossfader: {:+.2}", controller.crossfader());
}
