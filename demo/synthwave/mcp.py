"""Minimal MCP client for `sounder --mcp` over standard input and output.

Usage: `s = Sounder()`, then `s.call(tool, **args)`. Sounder gets its own HOME and XDG
folders in `.mcp-run/` next to this file (or in the folder of `SOUNDER_RUN_DIR`), and no
sound server.
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../.."))
RUN = os.environ.get("SOUNDER_RUN_DIR", os.path.join(HERE, ".mcp-run"))


def isolated_env():
    """The environment of Sounder: no folder and no sound server of the user."""
    env = dict(os.environ)
    for name in ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME",
                 "XDG_RUNTIME_DIR"):
        env[name] = os.path.join(RUN, name.lower())
        os.makedirs(env[name], mode=0o700, exist_ok=True)
    env["PULSE_SERVER"] = "unix:" + os.path.join(RUN, "no-pulse")
    env["PIPEWIRE_REMOTE"] = os.path.join(RUN, "no-pipewire")
    return env


class Sounder:
    """A running Sounder without a window and without an audio device."""

    def __init__(self, allow=()):
        env = isolated_env()
        args = [os.path.join(ROOT, "target/release/sounder"), "--mcp", "--no-audio",
                "--allow-path", os.path.join(ROOT, "demo")]
        for folder in allow:
            args += ["--allow-path", folder]
        self.log = open(os.path.join(RUN, "sounder.log"), "a")
        self.process = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=self.log, env=env, text=True, bufsize=1)
        self.last_id = 0
        self.rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                "clientInfo": {"name": "synthwave-demo", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, message):
        self.process.stdin.write(json.dumps(message) + "\n")
        self.process.stdin.flush()

    def rpc(self, method, params):
        """Send a request and wait for its answer."""
        self.last_id += 1
        self.send({"jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params})
        while True:
            line = self.process.stdout.readline()
            if not line:
                raise RuntimeError("Sounder closed the pipe")
            message = json.loads(line)
            if message.get("id") == self.last_id:
                if "error" in message:
                    raise RuntimeError(json.dumps(message["error"]))
                return message["result"]

    def call(self, tool, **args):
        """Call a tool. Gives the `result` of the envelope, or the summary if there is none."""
        args = {k: v for k, v in args.items() if v is not None}
        answer = self.rpc("tools/call", {"name": tool, "arguments": args})
        text = "\n".join(c.get("text", "") for c in answer.get("content", []) if c.get("type") == "text")
        if answer.get("isError"):
            print(f"!! {tool} {json.dumps(args)[:300]} -> {text}", file=sys.stderr)
            raise RuntimeError(text)
        try:
            envelope = json.loads(text)
        except ValueError:
            return text
        for message in envelope.get("messages") or []:
            print(f"   [{tool}] {message}")
        return envelope.get("result") or envelope.get("summary")

    def close(self):
        """Close the standard input: Sounder ends after its running exports."""
        self.process.stdin.close()
        try:
            self.process.wait(timeout=60)
        except subprocess.TimeoutExpired:
            self.process.terminate()
            self.process.wait(timeout=10)
        self.log.close()
