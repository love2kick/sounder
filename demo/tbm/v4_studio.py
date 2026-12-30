"""Helpers around the MCP tools of Sounder: tracks, sounds, effects, clips and automation."""
import json
import os

import mcp

ROOT = mcp.ROOT
PRESETS = f"preset:{ROOT}/presets/"
AUDIO = f"{ROOT}/demo/audio/"
KITS = f"{ROOT}/demo/kits/"


def isolate():
    """Give Sounder no folder and no sound server of the user. `mcp.py` sets the HOME."""
    for name in ("XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR"):
        os.environ[name] = os.path.join(mcp.SCR, name.lower())
        os.makedirs(os.environ[name], mode=0o700, exist_ok=True)
    os.environ["PULSE_SERVER"] = "unix:" + os.path.join(mcp.SCR, "no-pulse")
    os.environ["PIPEWIRE_REMOTE"] = os.path.join(mcp.SCR, "no-pipewire")


def words(params):
    """`Pad_1_Decay="300 ms"` in Python is the parameter `Pad 1 Decay`, `Pre__delay` is `Pre-delay`."""
    return {k.replace("__", "-").replace("_", " "): v for k, v in params.items()}


class Studio:
    """One open project of Sounder."""

    def __init__(self, allow=()):
        isolate()
        self.sounder = mcp.Sounder([part for folder in allow for part in ("--allow-path", folder)])

    def call(self, tool, **args):
        return json.loads(self.sounder.call(tool, quiet=True, **args))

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
        for param, value in words(params).items():
            self.call("param_set", track=number, param=param, value=value)
        return number

    def patch(self, track, **parts):
        """Change a synth with the JSON patch of `synth_patch_write`."""
        return self.call("synth_patch_write", track=track, patch=parts)

    def table(self, track, osc=1, **recipe):
        """Make a wavetable for an oscillator."""
        self.call("wavetable_make", track=track, osc=osc, **recipe)

    def mod(self, track, source, target, amount, **settings):
        """Add a route of the Mod kit. `settings` are the settings of the source."""
        self.call("mod_route", track=track, source=source, target=target, amount=amount, settings=settings or None)

    def tracks(self):
        return self.call("project_info")["tracks"]

    def group(self, name, tracks):
        """Put tracks into a new group. The numbers of the tracks change."""
        before = {t["track"] for t in self.tracks()}
        self.console("grouptracks " + " ".join(str(t) for t in tracks))
        after = self.tracks()
        fresh = [t for t in after if t["track"] not in before] or [t for t in after if t.get("kind") == "group"]
        self.call("track_set", track=fresh[-1]["track"], name=name)

    # --- Effects ---

    def fx(self, where, kind, preset=None, **params):
        """Add an effect to a track (a number) or to a return track or the master (a name)."""
        target = {"channel": where} if isinstance(where, str) else {"track": where}
        key = f"{PRESETS}builtin.{kind}/{preset}.sounderpreset" if preset else f"effect:{kind}"
        device = self.call("device_add", key=key, **target)["new_devices"][-1]["device"]
        for name, value in words(params).items():
            self.call("param_set", device=device, param=name, value=value)
        return device

    def eq(self, where, *points):
        """Add an EQ. A point is (number, type, frequency, gain in dB, Q). Without a type, point 1 is a
        low shelf, 2 to 4 are bells, 5 is a high shelf."""
        device = self.fx(where, "eq")
        for number, kind, freq, gain, *q in points:
            values = {"freq": freq, "gain": f"{gain} dB"}
            if kind:
                values["type"] = kind
            if q:
                values["Q"] = q[0]
            for name, value in values.items():
                self.call("param_set", device=device, param=f"Point {number} {name}", value=value)
        return device

    def duck(self, where, source, threshold, ratio="6", release="120 ms", attack="1 ms", **params):
        """Add a compressor that the kick (`source`) pushes down."""
        device = self.fx(where, "compressor", Threshold=threshold, Ratio=ratio, Attack=attack, Release=release, **params)
        self.console(f"sidechain d{device} {source}")
        return device

    # --- Clips ---

    def clip(self, track, bar, bars, notes, name):
        """Make a clip on the timeline. The times of the notes start at the clip."""
        if not notes:
            return
        clip = self.call("clip_create", track=track, bar=bar, bars=bars, name=name)["clip"]
        for first in range(0, len(notes), 900):
            self.call("notes_write", track=track, clip=clip, notes=notes[first:first + 900],
                      mode="add" if first else "replace")

    # --- Automation ---

    def automate(self, owner, target, points):
        """Write an automation lane. A point is (bar, value), the bar can have a fraction."""
        self.call("automation_write", owner=str(owner), target=target, replace=True,
                  points=[{"beat": round((bar - 1) * 4, 4), "value": value} for bar, value in points])

    def param_number(self, name, **where):
        return next(p["param"] for p in self.call("params_read", **where)["items"] if p["name"] == name)

    def automate_device(self, owner, device, name, points):
        self.automate(owner, f"d{device}:{self.param_number(name, device=device)}", points)

    def automate_instrument(self, track, name, points):
        self.automate(track, f"inst:{self.param_number(name, track=track)}", points)
