"""Helpers around the MCP tools of Sounder for the upgrade of an open project (v3)."""
import json

from mcp import ROOT, Sounder

PRESETS = f"preset:{ROOT}/presets/"
AUDIO = f"{ROOT}/demo/audio/"


def words(params):
    """`Osc_1_wave="Saw"` in Python is the parameter `Osc 1 wave`, `Pre__delay` is `Pre-delay`."""
    return {k.replace("__", "-").replace("_", " "): v for k, v in params.items()}


class Studio:
    """An open project. The methods take the names of tracks, not their numbers."""

    def __init__(self, project, allow=()):
        args = [part for folder in allow for part in ("--allow-path", folder)]
        self.sounder = Sounder(args)
        self.call("project_open", path=project)
        self.refresh()

    def call(self, tool, **args):
        """Call a tool. Prints the messages of Sounder, for example a value that was outside its range."""
        args = {k: v for k, v in args.items() if v is not None}
        answer = self.sounder.rpc("tools/call", {"name": tool, "arguments": args})
        text = "".join(c.get("text", "") for c in answer["content"] if c.get("type") == "text")
        if answer.get("isError"):
            raise RuntimeError(f"{tool} {args}: {text}")
        envelope = json.loads(text)
        for message in envelope.get("messages", []):
            print(f"{tool} {str(args)[:120]}: {message}")
        return envelope["result"]

    def console(self, line):
        return self.call("console", line=line)

    def refresh(self):
        """Read the tracks again: a new group changes the numbers."""
        self.info = self.call("project_info")
        self.number = {t["name"]: t["track"] for t in self.info["tracks"]}

    def owner(self, where):
        """The owner of a lane or a send: `r1` and `master` stay, a name becomes a number."""
        return str(self.number.get(where, where))

    # --- Clips ---

    def read_clips(self):
        """Give the notes of all timeline clips by the name of the clip."""
        notes = {}
        for track in self.info["tracks"]:
            for clip in track["clips"]:
                items = self.call("notes_read", track=track["track"], clip=clip["clip"])["notes"]
                keep = ("pitch", "start", "length", "velocity", "pitch_offset")
                notes[clip["name"]] = [{k: n[k] for k in keep if n.get(k) is not None} for n in items]
        return notes

    def clear_arrangement(self):
        """Remove all clips, locators, scenes and automation. The instruments and the mix stay."""
        for track in self.info["tracks"]:
            for clip in track["clips"]:
                self.console(f"delete c{clip['clip']}")
            self.console(f"autoclear {track['track']}")
        self.console("autoclear master")
        for _ in self.info["sections"]:
            self.console("locdel 1")
        self.console("addscene New")
        for _ in self.info["scenes"]:
            self.console("removescene 1")

    def clip(self, name, bar, bars, notes, title):
        track = self.number[name]
        clip = self.call("clip_create", track=track, bar=bar, bars=bars, name=title)["clip"]
        for first in range(0, len(notes), 900):
            self.call("notes_write", track=track, clip=clip, notes=notes[first:first + 900],
                      mode="add" if first else "replace")

    # --- Tracks and instruments ---

    def track(self, name, instrument=None, preset=None):
        """Add a MIDI track with an instrument (a browser key) or a preset (`folder/name`)."""
        number = self.call("track_add", kind="midi", name=name)["track"]
        if instrument:
            self.call("device_add", key=instrument, track=number)
        if preset:
            self.call("device_add", key=f"{PRESETS}{preset}.sounderpreset", track=number)
        self.call("track_set", track=number, arm=False)
        self.number[name] = number

    def patch(self, name, **parts):
        """Change a synth with the JSON patch of `synth_patch_write`."""
        self.call("synth_patch_write", track=self.number[name], patch=parts)

    def group(self, name, members):
        self.console("grouptracks " + " ".join(str(self.number[m]) for m in members))
        old = set(self.number)
        self.refresh()
        fresh = next(t for t in self.info["tracks"] if t["name"] not in old)
        self.call("track_set", track=fresh["track"], name=name)
        self.refresh()

    # --- Effects ---

    def where(self, name):
        return {"track": self.number[name]} if name in self.number else {"channel": name}

    def fx(self, name, kind, position=None, preset=None, **params):
        """Add an effect to a track, a return track or the master. Gives the device number."""
        key = f"{PRESETS}builtin.{kind}/{preset}.sounderpreset" if preset else f"effect:{kind}"
        device = self.call("device_add", key=key, position=position, **self.where(name))["new_devices"][-1]["device"]
        self.tune(device, **params)
        return device

    def tune(self, device, **params):
        for name, value in words(params).items():
            self.call("param_set", device=device, param=name, value=value)

    def device(self, where, kind):
        """The number of the first device with this name on a track, a return track or the master."""
        if where == "master":
            devices = self.info["master_devices"]
        elif where in self.number:
            devices = next(t for t in self.info["tracks"] if t["name"] == where)["devices"]
        else:
            devices = next(r for r in self.info["returns"] if r["return"] == where)["devices"]
        return next(d["device"] for d in devices if d["name"] == kind)

    def eq(self, name, *points):
        """Add an EQ. A point is (number, type or None, frequency, gain in dB, Q)."""
        device = self.fx(name, "eq")
        for number, kind, freq, gain, *q in points:
            values = {"type": kind, "freq": freq, "gain": f"{gain} dB", "Q": q[0] if q else None}
            for key, value in values.items():
                if value is not None:
                    self.call("param_set", device=device, param=f"Point {number} {key}", value=value)

    def duck(self, name, threshold, ratio="4", release="100 ms"):
        """Add a compressor that the kick pushes down."""
        device = self.fx(name, "compressor", Threshold=threshold, Ratio=ratio, Attack="1 ms", Release=release)
        self.console(f"sidechain d{device} {self.number['Kick']}")

    def send(self, name, target, level):
        self.console(f"send {self.owner(name)} {target} {level}db")

    # --- Automation ---

    def lane(self, where, target, points):
        """Write an automation lane. A point is (bar, value), the bar can have a fraction."""
        self.call("automation_write", owner=self.owner(where), target=target, replace=True,
                  points=[{"beat": round((bar - 1) * 4, 4), "value": value} for bar, value in points])

    def lane_of(self, where, device, param, points):
        """Write a lane of a device parameter, or of the instrument if the device is None."""
        source = {"device": device} if device else {"track": self.number[where]}
        items = self.call("params_read", **source)["items"]
        number = next(p["param"] for p in items if p["name"] == param)
        self.lane(where, f"d{device}:{number}" if device else f"inst:{number}", points)

    def switch(self, where, device, param, off, on, spans):
        """Turn a step parameter on for the given spans of bars (from, to)."""
        points = [(1, off)]
        for first, last in spans:
            points += [(first - 0.001, off), (first, on), (last - 0.001, on), (last, off)]
        self.lane_of(where, device, param, points)

    def close(self):
        self.sounder.close()


