"""Helpers around the MCP tools of Sounder: tracks, sounds, effects, clips and automation."""
import os

from mcp import ROOT, Sounder
from score import beat_at

PRESETS = f"preset:{ROOT}/presets/"
AUDIO = f"{ROOT}/demo/audio/"
KITS = f"{ROOT}/demo/kits/"


def words(params):
    """`Osc_1_wave="Saw"` in Python is the parameter `Osc 1 wave`, `Ping__pong` is `Ping-pong`."""
    return {k.replace("__", "-").replace("_", " "): v for k, v in params.items()}


class Studio:
    """One open project of Sounder."""

    def __init__(self, allow=()):
        self.sounder = Sounder(allow)

    def call(self, tool, **args):
        return self.sounder.call(tool, **args)

    def console(self, line):
        return self.call("console", line=line)

    # --- Tracks and instruments ---

    def track(self, name, instrument=None, preset=None):
        """Add a MIDI track with an instrument (a browser key) and a preset (`folder/name`)."""
        number = self.call("track_add", kind="midi", name=name)["track"]
        if instrument:
            self.call("device_add", key=instrument, track=number)
        if preset:
            self.call("device_add", key=f"{PRESETS}{preset}.sounderpreset", track=number)
        self.call("track_set", track=number, arm=False)
        return number

    def drums(self, name, kit, samples=(), **params):
        """Add a drum machine with a kit. `samples` puts other samples on pads."""
        number = self.track(name, "instrument:drums")
        self.console(f"kit {number} {KITS}{kit}.sounderkit")
        for pad, sample in samples:
            self.call("device_add", key=f"sample:{AUDIO}drums/{sample}.wav", track=number, pad=pad)
        self.set(number, **params)
        return number

    def set(self, track, **params):
        """Set parameters of the instrument of a track."""
        for name, value in words(params).items():
            self.call("param_set", track=track, param=name, value=value)

    def patch(self, track, **parts):
        """Change a synth with the JSON patch of `synth_patch_write`."""
        return self.call("synth_patch_write", track=track, patch=parts)

    def mod(self, track, source, target, amount, **settings):
        """Add a route of the Mod kit. `settings` are the settings of the source."""
        self.call("mod_route", track=track, source=source, target=target, amount=amount,
                  settings=settings or None)

    def group(self, name, tracks):
        """Put tracks into a new group. Gives the new track numbers in the order of the names."""
        before = {t["track"] for t in self.tracks()}
        self.console("grouptracks " + " ".join(str(t) for t in tracks))
        tracks = self.tracks()
        fresh = [t for t in tracks if t["track"] not in before]
        number = (fresh or [t for t in tracks if t.get("kind") == "group"])[-1]["track"]
        self.call("track_set", track=number, name=name)
        return number

    def tracks(self):
        return self.call("project_info")["tracks"]

    # --- Effects ---

    def fx(self, where, kind, position=None, preset=None, **params):
        """Add an effect to a track (a number) or to a return track or the master (a name)."""
        target = {"channel": where} if isinstance(where, str) else {"track": where}
        key = f"{PRESETS}builtin.{kind}/{preset}.sounderpreset" if preset else f"effect:{kind}"
        device = self.call("device_add", key=key, position=position, **target)["new_devices"][-1]["device"]
        for name, value in words(params).items():
            self.call("param_set", device=device, param=name, value=value)
        return device

    def eq(self, where, *points, **params):
        """Add an EQ. A point is (number, type, frequency, gain in dB, Q). Point 1 is a low shelf,
        2 to 4 are bells, 5 is a high shelf, if the type is None."""
        device = self.fx(where, "eq")
        for number, kind, freq, gain, *q in points:
            values = {"freq": freq, "gain": f"{gain} dB"}
            if kind:
                values["type"] = kind
            if q:
                values["Q"] = q[0]
            for name, value in values.items():
                self.call("param_set", device=device, param=f"Point {number} {name}", value=value)
            if number > 5:
                self.call("param_set", device=device, param=f"Point {number} state", value="On")
        return device

    def duck(self, track, source, threshold, ratio="6", release="140 ms", attack="2 ms", **params):
        """Add a compressor that the kick (`source`) pushes down."""
        device = self.fx(track, "compressor", Threshold=threshold, Ratio=ratio, Attack=attack,
                         Release=release, **params)
        self.console(f"sidechain d{device} {source}")
        return device

    # --- Clips ---

    def clip(self, track, bar, bars, notes, name):
        """Make a clip on the timeline. `notes` are times from the start of the clip."""
        if not notes:
            return None
        clip = self.call("clip_create", track=track, bar=bar, bars=bars, name=name)["clip"]
        for first in range(0, len(notes), 900):
            self.call("notes_write", track=track, clip=clip, notes=notes[first:first + 900],
                      mode="add" if first else "replace")
        return clip

    # --- Automation ---

    def automate(self, owner, target, points):
        """Write an automation lane. A point is (bar, value), the bar can have a fraction."""
        self.call("automation_write", owner=str(owner), target=target, replace=True,
                  points=[{"beat": round(beat_at(bar), 4), "value": value} for bar, value in points])

    def param_number(self, name, track=None, device=None):
        items = self.call("params_read", track=track, device=device)["items"]
        return next(p["param"] for p in items if p["name"] == name)

    def automate_device(self, owner, device, name, points):
        self.automate(owner, f"d{device}:{self.param_number(name, device=device)}", points)

    def automate_instrument(self, track, name, points):
        self.automate(track, f"inst:{self.param_number(name, track=track)}", points)
