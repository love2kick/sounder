"""Minimal MCP stdio client for `sounder --mcp`.

Usage: import and call `Sounder(...)`, then `s.call(tool, **args)`.
"""
import json, os, subprocess, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
SCR = os.path.join(os.path.dirname(os.path.abspath(__file__)), ".mcp-run")


class Sounder:
    def __init__(self, files=(), log=None):
        home = os.path.join(SCR, "home")
        os.makedirs(home, exist_ok=True)
        env = dict(os.environ, HOME=home,
                   XDG_DATA_HOME=os.path.join(home, ".local/share"),
                   XDG_CONFIG_HOME=os.path.join(home, ".config"))
        args = [os.path.join(ROOT, "target/release/sounder"), "--mcp",
                "--no-audio",
                "--allow-path", os.path.join(ROOT, "demo"),
                *files]
        self.err = open(log or os.path.join(SCR, "sounder.log"), "a")
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=self.err, env=env, text=True, bufsize=1)
        self.id = 0
        r = self.rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                    "clientInfo": {"name": "claude-jcore", "version": "1"}})
        self.notify("notifications/initialized")
        self.info = r

    def notify(self, method, params=None):
        msg = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            msg["params"] = params
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()

    def rpc(self, method, params):
        self.id += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.id, "method": method,
                                       "params": params}) + "\n")
        self.p.stdin.flush()
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError("sounder closed the pipe")
            msg = json.loads(line)
            if msg.get("id") == self.id:
                if "error" in msg:
                    raise RuntimeError(json.dumps(msg["error"]))
                return msg["result"]

    def call(self, tool, quiet=False, **args):
        args = {k: v for k, v in args.items() if v is not None}
        r = self.rpc("tools/call", {"name": tool, "arguments": args})
        text = "\n".join(c.get("text", "") for c in r.get("content", []) if c.get("type") == "text")
        if r.get("isError"):
            print(f"!! {tool} {json.dumps(args)[:200]} -> {text}", file=sys.stderr)
            raise RuntimeError(text)
        # Phase 94: answers come as {"summary", "result", "messages"}: give the result.
        try:
            env = json.loads(text)
            if isinstance(env, dict) and "result" in env and "summary" in env:
                text = json.dumps(env["result"]) if env["result"] not in (None, {}) else json.dumps(env["summary"])
        except ValueError:
            pass
        if not quiet:
            print(f"{tool}: {text[:400]}")
        return text

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(timeout=20)
        except Exception:
            self.p.terminate()
            self.p.wait(timeout=10)


def compact(params_json):
    """Give one line per parameter: number name=text."""
    out = []
    for p in json.loads(params_json):
        out.append(f"{p['param']}:{p['name']}={p['text']}")
    return " | ".join(out)
