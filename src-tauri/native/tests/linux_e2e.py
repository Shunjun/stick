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
                ["xvfb-run", "-a", "dbus-run-session", "--", "sh", "-c",
                 'echo "$DISPLAY" > "$1/display"; echo "$XAUTHORITY" >> "$1/display"; exec WebKitWebDriver -p "$2"',
                 "stick-test", str(directory), str(port)],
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
        if self.proc.poll() is not None:
            return
        if self.endpoint:
            with contextlib.suppress(Exception):
                request(self.endpoint, method="DELETE")
        with contextlib.suppress(ProcessLookupError):
            os.killpg(self.proc.pid, signal.SIGTERM)
        self.proc.wait(timeout=10)


def image_test(a, b, stack):
    fixture = Path(__file__).with_name("clipboard_fixture.py")

    def env(client):
        display, auth = (client.directory/"display").read_text().splitlines()
        return dict(os.environ, DISPLAY=display, XAUTHORITY=auth)

    def offer(pixel):
        before = b.history()[0]["recency"]
        process = subprocess.Popen([sys.executable, fixture, str(pixel)],env=env(a))
        stack.callback(process.terminate)
        eventually(lambda: b.history()[0]["recency"] > before, "remote image missing")
        row = b.history()[0]
        assert row["kind"] == "image" and row["remote"] and row["thumbnail"]
        return row["id"]

    def read():
        return subprocess.check_output([sys.executable, fixture, "read"],env=env(b),timeout=5).decode().strip()

    cached = offer(18)
    time.sleep(.25)
    assert b.history()[0]["remote"]
    assert read()=="389 215 18"
    eventually(lambda: "remote" not in b.history()[0],"image was not cached")
    offer(19)
    os.killpg(a.proc.pid,signal.SIGSTOP)
    try:
        start=time.monotonic()
        assert read()=="empty"
        assert time.monotonic()-start<1.6
    finally:
        os.killpg(a.proc.pid,signal.SIGCONT)
    eventually(lambda: "remote" not in b.history()[0],"late cache fill")
    assert read()=="389 215 19"
    # A late result can update the cache, never a newer clipboard.
    pending = offer(21)
    os.killpg(a.proc.pid, signal.SIGSTOP)
    try:
        assert read() == "empty"
        b.invoke("copy_entry", {"id": cached})
    finally:
        os.killpg(a.proc.pid, signal.SIGCONT)
    eventually(lambda: any(row["id"] == pending and "remote" not in row for row in b.history()),
               "download was not cached after changing the clipboard")
    assert read() == "389 215 18"
    offer(20)
    a.close()
    eventually(lambda:not any(p["online"] for p in b.invoke("get_state")["peers"]),"source still online")
    assert read()=="empty"
    b.invoke("copy_entry",{"id":cached})
    assert read()=="389 215 18"
    print("PASS: preview only, native delayed read, timeout, retry, offline failure, local cache")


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
        a.js("document.querySelectorAll('nav button')[2].click()")
        a.invoke("send_text", {"text": "smoke"})
        eventually(lambda: len(b.history()) == 1, "Remote transaction missing")
        eventually(lambda: "已全部送达" in a.js("return document.body.innerText"), "Delivery ACK missing")
        assert len(a.history()) == 1 and b.history()[0]["text"] == "smoke"
        handler = b.js("""window.confirmations = [];
            return window.__TAURI_INTERNALS__.transformCallback(({payload}) => {
                if (payload.total === 1 && payload.confirmed === 1) window.confirmations.push(payload);
            });""")
        b.invoke("plugin:event|listen", {"event": "stick-delivery", "target": {"kind": "Any"}, "handler": handler})
        first_a, first_b = a.history()[0], b.history()[0]
        a.invoke("send_text", {"text": "other"})
        eventually(lambda: len(b.history()) == 2, "Second text missing")
        b.invoke("copy_entry", {"id": first_b["id"]})
        eventually(lambda: a.history()[0]["id"] == first_a["id"], "History copy did not send")
        second_a, second_b = a.history()[0], b.history()[0]
        assert second_a["recency"] == first_a["recency"] + 2
        assert second_b["recency"] == first_b["recency"] + 2
        b.invoke("import_clipboard")
        eventually(lambda: a.history()[0]["recency"] > second_a["recency"], "Clipboard import did not send")
        time.sleep(0.5)
        for client, first, second in [(a, first_a, second_a), (b, first_b, second_b)]:
            newest, other = client.history()
            assert newest["id"] == first["id"] and newest["recency"] == second["recency"] + 1
            previous = client.invoke("list_history", {"query": "", "before": newest["recency"], "limit": 1})
            assert previous == [other]
        eventually(lambda: b.js("return window.confirmations.length") == 2, "Repeated sends missing ACKs")
        assert sorted((ack["id"], ack["recency"]) for ack in b.js("return window.confirmations")) == [
            (first_b["id"], second_b["recency"]), (first_b["id"], second_b["recency"] + 1)]
        a.invoke("delete_entry", {"id": first_a["id"]})
        assert [row["text"] for row in a.history()] == ["other"]
        a.invoke("send_text", {"text": " #Ffc300 "})
        eventually(lambda: b.history()[0]["kind"] == "color", "Remote color not recognized")
        for client in (a, b):
            results = client.invoke("list_history", {"kind": "color", "query": "FFC", "before": None, "limit": 1})
            assert len(results) == 1 and results[0]["detail"] == "#ffc300"
            assert results[0]["text"] == " #Ffc300 "
            assert client.invoke("history_count", {"kind": "text", "query": "FFC"}) == 0
        assert b.js("return !document.querySelector('.entries') && !document.querySelector('input[type=search]')")
        b.js("document.querySelectorAll('input[type=radio]')[3].click()")
        eventually(lambda: b.invoke("get_state")["settings"]["edge"] == "right", "Position was not saved")
        b.js("document.querySelector('main .title button').click()")
        eventually(lambda: b.js("return !!document.querySelector('dialog.right[open] .entries')"), "Missing shelf")
        b.js("document.querySelector('.gear').click()")
        eventually(lambda: b.js("return !document.querySelector('dialog[open]')"), "Gear did not open settings")
        policy = dict(b.invoke("get_state")["settings"], limit=2, hours=168, imageHours=6)
        assert b.invoke("preview_settings", {"settings": policy}) == 1
        assert len(b.history()) == 3
        b.invoke("save_settings", {"settings": policy, "confirmed": 1})
        assert b.invoke("get_state")["settings"] == policy and len(b.history()) == 2
        b.invoke("save_settings", {"settings": dict(policy, limit=1000), "confirmed": 0})
        print("PASS: four-edge setting, shelf, gear, retention preview and cleanup")
        if "--images" in sys.argv:
            image_test(a,b,stack)
        print("PASS: paired Tauri hosts, native clipboard, persisted delivery, ACKs, deletion, color filters")


if __name__ == "__main__":
    test(str(Path(sys.argv[1]).resolve(strict=True)))
