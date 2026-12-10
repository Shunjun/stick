"""Exercise two packaged Tauri apps in separate, disposable X11 displays.

Usage: python3 linux_e2e.py /path/to/stick
Requires WebKitWebDriver, dbus-run-session and xvfb-run.
"""
import contextlib
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request


def request(url, data=None, method=None):
    payload = None if data is None else json.dumps(data).encode()
    req = urllib.request.Request(url, data=payload, method=method,
                                 headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=60) as response:
            return json.load(response)["value"]
    except urllib.error.HTTPError as exc:
        raise RuntimeError(exc.read().decode()) from None


def eventually(predicate, description):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.1)
    raise AssertionError(description)


class Client:
    def __init__(self, binary, directory):
        self.endpoint = None
        self.binary = binary
        self.directory = directory
        directory.mkdir()
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        self.url = f"http://127.0.0.1:{port}"
        env = dict(os.environ, XDG_DATA_HOME=str(directory / "data"),
                   XDG_CONFIG_HOME=str(directory / "config"),
                   XDG_CACHE_HOME=str(directory / "cache"),
                   TAURI_WEBVIEW_AUTOMATION="true", WEBKIT_DISABLE_COMPOSITING_MODE="1")
        with (directory / "driver.log").open("w") as log:
            self.proc = subprocess.Popen(
                ["xvfb-run", "-a", "dbus-run-session", "--", "WebKitWebDriver", "-p", str(port)],
                env=env, stdout=log, stderr=log, start_new_session=True)

    def connect(self):
        def ready():
            try:
                return request(self.url + "/status")["ready"]
            except OSError:
                return False
        eventually(ready, "WebDriver did not start")
        options = {"webkitgtk:browserOptions": {"binary": self.binary, "args": []}}
        session = request(self.url + "/session", {"capabilities": {"alwaysMatch": options}})
        self.endpoint = self.url + "/session/" + session["sessionId"]
        eventually(lambda: self.js("return !!document.querySelector('h1') && !!window.__TAURI_INTERNALS__"),
                   "The production UI did not initialize")

    def js(self, script):
        return request(self.endpoint + "/execute/sync", {"script": script, "args": []})

    def invoke(self, name, args=None):
        script = """
            const [name, args, done] = arguments;
            window.__TAURI_INTERNALS__.invoke(name, args).then(
                value => done({result: value ?? null}), error => done({error: String(error)}));
        """
        reply = request(self.endpoint + "/execute/async", {"script": script, "args": [name, args or {}]})
        if "error" in reply:
            raise RuntimeError(reply["error"])
        return reply["result"]

    def history(self):
        return self.invoke("list_history", {"query": "", "before": None, "limit": 10})

    def close(self):
        if self.endpoint:
            with contextlib.suppress(Exception):
                request(self.endpoint, method="DELETE")
        with contextlib.suppress(ProcessLookupError):
            os.killpg(self.proc.pid, signal.SIGTERM)
        self.proc.wait(timeout=10)


def test(binary):
    with tempfile.TemporaryDirectory(prefix="stick-e2e-") as temp, contextlib.ExitStack() as stack:
        a = Client(binary, Path(temp) / "A")
        stack.callback(a.close)
        b = Client(binary, Path(temp) / "B")
        stack.callback(b.close)
        a.connect()
        b.connect()
        assert a.invoke("get_state")["groupId"] is None
        b.invoke("join_group", {"invite": a.invoke("create_invite")})
        eventually(lambda: any(p["online"] for p in a.invoke("get_state")["peers"]), "Pairing failed")
        a.invoke("send_text", {"text": "smoke"})
        eventually(lambda: len(b.history()) == 1, "Remote transaction missing")
        eventually(lambda: "已全部送达" in a.js("return document.body.innerText"), "Delivery ACK missing")
        assert len(a.history()) == 1 and b.history()[0]["text"] == "smoke"
        b.invoke("copy_entry", {"id": b.history()[0]["id"]})
        eventually(lambda: len(a.history()) == 2, "History copy did not send")
        time.sleep(0.5)
        assert len(a.history()) == len(b.history()) == 2, "Native write echoed"
        b.invoke("import_clipboard")
        eventually(lambda: len(a.history()) == 3, "Explicit clipboard import did not send")
        assert len(b.history()) == 3
        newest = a.history()[0]["id"]
        previous = a.invoke("list_history", {"query": "smok", "before": newest, "limit": 1})
        assert len(previous) == 1 and previous[0]["id"] < newest
        a.invoke("delete_entry", {"id": newest})
        assert len(a.history()) == 2
        print("PASS: paired Tauri hosts, native clipboard, persisted delivery, acknowledgment, deletion")


if __name__ == "__main__":
    test(str(Path(sys.argv[1]).resolve(strict=True)))
