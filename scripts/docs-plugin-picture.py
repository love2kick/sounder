#!/usr/bin/env python3
"""Make docs/images/readme-plugin-window.png: Sounder with the window of a VST3 plugin.

A plugin window is an X11 window of its own, so docs-pictures.sh cannot show it. This
script starts a second X server (Xvfb, else Xephyr, which opens one window on your
desktop for about 30 seconds), a window manager and Sounder with a home folder of its
own. The picture shows only the second X server.

Usage: scripts/docs-plugin-picture.py [--plugin BUNDLE.vst3] [FILE]

Without --plugin, the picture shows the test plugin of this repository. With it, the
script uses a copy of an effect that is on this computer. The plugin gets the empty home folder.

It needs Linux, Python 3, `xwd`, `metacity`, and `Xvfb` or `Xephyr`.
"""

import argparse
import ctypes
import json
import os
import shutil
import struct
import subprocess
import tempfile
import time
import urllib.request
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SIZE = (1600, 960)
PORT = 47343
TOKEN = "FALSE-TOKEN-FOR-PICTURES"
SONG = "demo/jcore/neon_sakura_overdrive.sounder"


class Client:
    """A small MCP client for the server of the window."""

    def __init__(self):
        self.session = None
        self.id = 0
        info = {"name": "example-agent", "version": "1"}
        self.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                 "clientInfo": info})
        self.send("notifications/initialized", None)

    def send(self, method, params):
        """Send one message and give the result of its answer."""
        message = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            self.id += 1
            message.update(id=self.id, params=params)
        headers = {"Content-Type": "application/json", "Authorization": f"Bearer {TOKEN}",
                   "Accept": "application/json, text/event-stream"}
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        request = urllib.request.Request(f"http://127.0.0.1:{PORT}/mcp",
                                         json.dumps(message).encode(), headers)
        with urllib.request.urlopen(request, timeout=60) as answer:
            self.session = answer.headers.get("Mcp-Session-Id") or self.session
            lines = answer.read().decode().splitlines()
        data = [json.loads(line[5:]) for line in lines if line.startswith("data:") and line[5:].strip()]
        return next((d["result"] for d in data if "result" in d), None)

    def call(self, tool, **arguments):
        """Call a tool and give the field `result` of its answer."""
        answer = self.send("tools/call", {"name": tool, "arguments": arguments})
        text = answer["content"][0]["text"]
        if answer.get("isError"):
            raise RuntimeError(f"{tool}: {text}")
        return json.loads(text)["result"]


def environment(home, display):
    """Give an environment without the settings, the sound and the desktop of the user."""
    run = os.path.join(home, "run")
    os.makedirs(run, mode=0o700)
    keep = {key: os.environ[key] for key in ("PATH", "LANG") if key in os.environ}
    none = os.path.join(home, "none")
    return dict(keep, HOME=home, DISPLAY=display, XDG_RUNTIME_DIR=run,
                XDG_CONFIG_HOME=os.path.join(home, "config"), XDG_DATA_HOME=os.path.join(home, "data"),
                XDG_CACHE_HOME=os.path.join(home, "cache"), XDG_STATE_HOME=os.path.join(home, "state"),
                SOUNDER_VIEW="arrangement",
                PULSE_SERVER=none, PIPEWIRE_REMOTE=none, GSETTINGS_BACKEND="memory",
                DBUS_SESSION_BUS_ADDRESS=f"unix:path={none}")


def write_png(path, dump):
    """Write the output of `xwd` (24 or 32 bits for each pixel, blue first) as an RGB PNG file."""
    head = struct.unpack(">25I", dump[:100])
    width, height, row = head[4], head[5], head[12]
    step = head[11] // 8
    if step not in (3, 4):
        raise RuntimeError(f"{head[11]} bits for each pixel, not 24 or 32")
    start = head[0] + head[19] * 12
    lines = []
    for y in range(height):
        line = dump[start + y * row:][:width * step]
        rgb = bytearray(width * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = line[2::step], line[1::step], line[0::step]
        lines.append(b"\0" + rgb)

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    with open(path, "wb") as file:
        file.write(b"\x89PNG\r\n\x1a\n"
                   + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                   + chunk(b"IDAT", zlib.compress(b"".join(lines), 9)) + chunk(b"IEND", b""))


def server_command(display):
    """Give the command of the second X server."""
    width, height = SIZE
    if shutil.which("Xvfb"):
        return ["Xvfb", display, "-screen", "0", f"{width}x{height}x24", "-nolisten", "tcp"]
    return ["Xephyr", display, "-screen", f"{width}x{height}", "-title", "Sounder picture",
            "-nolisten", "tcp"]


def prepare(home, plugin):
    """Build the programs, and put the plugin and the settings into `home`."""
    subprocess.run(["cargo", "build", "--release", "--bin", "sounder"], cwd=ROOT, check=True)
    if plugin:
        shutil.copytree(plugin, os.path.join(home, ".vst3", os.path.basename(plugin)))
    else:
        subprocess.run(["cargo", "build", "-p", "sounder-test-plugins"], cwd=ROOT, check=True)
        bundle = os.path.join(home, ".vst3/SounderTest.vst3/Contents", f"{os.uname().machine}-linux")
        os.makedirs(bundle)
        library = os.path.join(ROOT, "target/debug/libsounder_test_plugins.so")
        shutil.copy(library, os.path.join(bundle, "SounderTest.so"))
    # A copy of the song: Sounder writes its lock file and its autosave next to it.
    shutil.copytree(os.path.join(ROOT, "demo/audio"), os.path.join(home, "demo/audio"))
    os.makedirs(os.path.join(home, "demo/jcore"))
    shutil.copy(os.path.join(ROOT, SONG), os.path.join(home, SONG))
    folder = os.path.join(home, "config/sounder")
    os.makedirs(folder)
    with open(os.path.join(folder, "settings.ron"), "w", encoding="utf-8") as file:
        file.write(f'(agent_server: true, agent_port: {PORT}, agent_token: "{TOKEN}", '
                   'show_info: false, realtime: false, block_size: Some(1024), zoom: 1.1)')


def move_pointer(name):
    """Move the pointer of the second X server into a corner: no tooltip shows."""
    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    display = ctypes.c_void_p(x11.XOpenDisplay(name.encode()))
    x11.XDefaultRootWindow.restype = ctypes.c_ulong
    root = ctypes.c_ulong(x11.XDefaultRootWindow(display))
    x11.XWarpPointer(display, None, root, 0, 0, 0, 0, SIZE[0] - 1, SIZE[1] - 1)
    x11.XCloseDisplay(display)


def take_picture(client, path, env, plugin):
    """Bring the window to the state of the picture and write the file."""
    tracks = client.call("project_info")["tracks"]
    bus = next(t for t in tracks if t["name"] == "Drum bus")
    query = os.path.splitext(os.path.basename(plugin))[0] if plugin else "VST3 Window"
    items = client.call("browser_search", query=query)["items"]
    if not items:
        raise RuntimeError(f"Sounder does not find the plugin {query}")
    added = client.call("device_add", track=bus["track"], key=items[0]["key"])
    device = added["new_devices"][0]["device"]
    if not plugin:
        client.call("param_set", device=device, param="1", value=0.7)
    client.call("ui_click", target={"label": "Open window"})
    client.call("transport", action="play", bar=25)
    move_pointer(env["DISPLAY"])
    time.sleep(12)
    dump = subprocess.run(["xwd", "-root", "-silent"], env=env, check=True, capture_output=True)
    write_png(path, dump.stdout)


def main():
    default = os.path.join(ROOT, "docs/images/readme-plugin-window.png")
    parser = argparse.ArgumentParser(description="Make the picture of a plugin window.")
    parser.add_argument("--plugin", metavar="BUNDLE.vst3", help="an effect on this computer")
    parser.add_argument("file", nargs="?", default=default)
    options = parser.parse_args()
    path = os.path.abspath(options.file)
    plugin = os.path.abspath(options.plugin) if options.plugin else None
    display = next(f":{n}" for n in range(90, 120) if not os.path.exists(f"/tmp/.X11-unix/X{n}"))
    os.makedirs(os.path.join(ROOT, "target/docs-pictures"), exist_ok=True)
    home = tempfile.mkdtemp(prefix="plugin-", dir=os.path.join(ROOT, "target/docs-pictures"))
    prepare(home, plugin)
    env = environment(home, display)
    server = subprocess.Popen(server_command(display), stderr=subprocess.DEVNULL)
    running = [server]
    try:
        time.sleep(1.5)
        with open(os.path.join(home, "log.txt"), "w", encoding="utf-8") as log:
            commands = [["metacity", "--sm-disable"],
                        [os.path.join(ROOT, "target/release/sounder"), "--device", "alsa:null",
                         os.path.join(home, SONG)]]
            for command in commands:
                running.append(subprocess.Popen(command, env=env, stdout=log, stderr=log, cwd=home))
                time.sleep(1)
            time.sleep(6)
            take_picture(Client(), path, env, plugin)
    finally:
        # Only the processes of this script, the last one first.
        for process in reversed(running):
            process.terminate()
            process.wait(timeout=20)
    print(f"{path}: {os.path.getsize(path) // 1024} KB (log: {home}/log.txt)")


if __name__ == "__main__":
    main()
