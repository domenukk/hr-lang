#!/usr/bin/env python3
"""End-to-end headless Chrome CDP verification for the HR-Lang browser playground."""

from __future__ import annotations

import base64
import functools
import http.server
import json
import os
import shutil
import signal
import socket
import socketserver
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.parse
import urllib.request
from pathlib import Path

sys.dont_write_bytecode = True

REPO_ROOT = Path(__file__).resolve().parent.parent
DIST_SITE = REPO_ROOT / "dist" / "site"


class _QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:
        return


class _ReusableTCPServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


class _CdpClient:
    """Minimal RFC 6455 loopback WebSocket client for Chrome DevTools Protocol."""

    def __init__(self, ws_url: str) -> None:
        parsed = urllib.parse.urlparse(ws_url)
        host = parsed.hostname or "127.0.0.1"
        port = parsed.port or 80
        path = parsed.path or "/"
        self._sock = socket.create_connection((host, port), timeout=15.0)
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        req = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        )
        self._sock.sendall(req.encode("ascii"))
        buf = b""
        while b"\r\n\r\n" not in buf:
            chunk = self._sock.recv(4096)
            if not chunk:
                raise RuntimeError("CDP handshake closed prematurely")
            buf += chunk
        header, self._rx_buf = buf.split(b"\r\n\r\n", 1)
        if b"101" not in header.splitlines()[0]:
            raise RuntimeError(f"CDP WebSocket upgrade failed: {header!r}")
        self._next_id = 0
        self.events: list[dict[str, object]] = []

    def close(self) -> None:
        self._sock.close()

    def _recv_exact(self, n: int) -> bytes:
        while len(self._rx_buf) < n:
            chunk = self._sock.recv(65536)
            if not chunk:
                raise RuntimeError("CDP socket closed while reading frame")
            self._rx_buf += chunk
        out = self._rx_buf[:n]
        self._rx_buf = self._rx_buf[n:]
        return out

    def _send_text(self, payload: str) -> None:
        raw = payload.encode("utf-8")
        mask = os.urandom(4)
        length = len(raw)
        header = bytearray([0x81])
        if length < 126:
            header.append(0x80 | length)
        elif length < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", length))
        header.extend(mask)
        masked = bytes(b ^ mask[i & 3] for i, b in enumerate(raw))
        self._sock.sendall(bytes(header) + masked)

    def _recv_frame(self) -> str:
        fragments: list[bytes] = []
        in_text = False
        while True:
            b0, b1 = self._recv_exact(2)
            fin = (b0 & 0x80) != 0
            opcode = b0 & 0x0F
            masked = (b1 & 0x80) != 0
            length = b1 & 0x7F
            if length == 126:
                (length,) = struct.unpack("!H", self._recv_exact(2))
            elif length == 127:
                (length,) = struct.unpack("!Q", self._recv_exact(8))
            mask_key = self._recv_exact(4) if masked else b""
            data = self._recv_exact(length)
            if masked:
                data = bytes(b ^ mask_key[i & 3] for i, b in enumerate(data))
            if opcode == 0x8:
                raise RuntimeError("CDP WebSocket closed by peer")
            if opcode == 0x9:
                pong = bytearray([0x8A, 0x80]) + os.urandom(4)
                self._sock.sendall(bytes(pong))
                continue
            if opcode == 0xA:
                continue
            if opcode == 0x1:
                fragments = [data]
                in_text = True
                if fin:
                    return data.decode("utf-8")
            elif opcode == 0x0 and in_text:
                fragments.append(data)
                if fin:
                    return b"".join(fragments).decode("utf-8")

    def call(self, method: str, params: dict[str, object] | None = None) -> dict[str, object]:
        self._next_id += 1
        req_id = self._next_id
        msg: dict[str, object] = {"id": req_id, "method": method}
        if params is not None:
            msg["params"] = params
        self._send_text(json.dumps(msg))
        while True:
            raw = self._recv_frame()
            obj = json.loads(raw)
            if obj.get("id") == req_id:
                if "error" in obj:
                    raise RuntimeError(f"CDP {method} failed: {obj['error']}")
                res = obj.get("result")
                return res if isinstance(res, dict) else {}
            self.events.append(obj)

    def eval_js(self, expression: str) -> object:
        res = self.call(
            "Runtime.evaluate",
            {"expression": expression, "returnByValue": True, "awaitPromise": True},
        )
        if "exceptionDetails" in res:
            raise RuntimeError(f"JS evaluation threw: {res['exceptionDetails']}")
        remote = res.get("result")
        if isinstance(remote, dict):
            return remote.get("value")
        return None


def _find_chrome() -> str | None:
    for name in ("google-chrome", "chromium", "chromium-browser"):
        found = shutil.which(name)
        if found:
            return found
    return None


def _terminate_process_group(proc: subprocess.Popen[bytes]) -> None:
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    except OSError as err:
        sys.stderr.write(f"[playground_e2e] killpg(SIGTERM) note: {err}\n")
        proc.terminate()
    try:
        proc.wait(timeout=5.0)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except OSError as err:
            sys.stderr.write(f"[playground_e2e] killpg(SIGKILL) note: {err}\n")
            proc.kill()
        proc.wait(timeout=5.0)


class PlaygroundEndToEndTest(unittest.TestCase):
    def setUp(self) -> None:
        chrome = _find_chrome()
        if chrome is None:
            self.skipTest("Headless Chrome/Chromium is not installed")
        index_html = DIST_SITE / "index.html"
        if not index_html.is_file() or not (DIST_SITE / "hr_frontend.wasm").is_file():
            self.fail(f"Built site missing in {DIST_SITE}; run site/build_site.py first")

        use_http = os.environ.get("HR_PG_USE_HTTP", "1") != "0"
        if use_http:
            handler = functools.partial(_QuietHandler, directory=str(DIST_SITE))
            srv = _ReusableTCPServer(("127.0.0.1", 0), handler)
            self.addCleanup(srv.server_close)
            self.addCleanup(srv.shutdown)
            http_port = srv.server_address[1]
            threading.Thread(target=srv.serve_forever, daemon=True).start()
            target_url = f"http://127.0.0.1:{http_port}/index.html"
        else:
            target_url = index_html.as_uri()

        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            cdp_port = s.getsockname()[1]

        profile_dir = tempfile.TemporaryDirectory(
            prefix="hr_pg_cdp_",
            ignore_cleanup_errors=True,
        )
        self.addCleanup(profile_dir.cleanup)

        chrome_env = dict(os.environ)
        chrome_env["DBUS_SESSION_BUS_ADDRESS"] = "/dev/null"
        chrome_proc = subprocess.Popen(
            [
                chrome,
                "--headless=new",
                "--no-sandbox",
                "--disable-gpu",
                "--disable-dev-shm-usage",
                "--no-proxy-server",
                "--disable-background-networking",
                "--disable-extensions",
                "--no-first-run",
                "--no-default-browser-check",
                "--allow-file-access-from-files",
                f"--user-data-dir={profile_dir.name}",
                f"--remote-debugging-port={cdp_port}",
                "--remote-allow-origins=*",
                target_url,
            ],
            env=chrome_env,
            start_new_session=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self.addCleanup(_terminate_process_group, chrome_proc)

        ws_url = self._wait_for_page_ws(cdp_port)
        self.cdp = _CdpClient(ws_url)
        self.addCleanup(self.cdp.close)
        self.cdp.call("Runtime.enable")
        self.cdp.call("Log.enable")

    def _wait_for_page_ws(self, cdp_port: int) -> str:
        deadline = time.monotonic() + 10.0
        last_err = "target not listed yet"
        while time.monotonic() < deadline:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{cdp_port}/json", timeout=1.0) as resp:
                    targets = json.loads(resp.read().decode("utf-8"))
                for t in targets:
                    if (
                        t.get("type") == "page"
                        and "index.html" in str(t.get("url", ""))
                        and "webSocketDebuggerUrl" in t
                    ):
                        return str(t["webSocketDebuggerUrl"])
            except OSError as err:
                last_err = str(err)
            time.sleep(0.1)
        self.fail(f"Timed out waiting for Chrome CDP target ({last_err})")

    def _wait_for_status(self, expected_prefix: str, timeout_s: float = 10.0) -> dict[str, object]:
        deadline = time.monotonic() + timeout_s
        last: dict[str, object] = {}
        while time.monotonic() < deadline:
            snap = self.cdp.eval_js(
                """(() => ({
                    status: document.getElementById('pg-status')?.textContent ?? '',
                    metrics: document.getElementById('pg-metrics')?.textContent ?? '',
                    output: document.getElementById('pg-output')?.textContent ?? '',
                    diags: Array.from(document.querySelectorAll('#pg-diagnostics .pg-diag-item')).map(e => e.textContent ?? ''),
                    runDisabled: document.getElementById('pg-run-btn')?.disabled ?? false,
                    stopHidden: document.getElementById('pg-stop-btn')?.hidden ?? true,
                    editor: document.getElementById('pg-editor')?.value ?? ''
                }))()"""
            )
            if isinstance(snap, dict):
                last = snap
                status = str(snap.get("status", ""))
                if status.startswith(expected_prefix) and not bool(snap.get("runDisabled", False)):
                    return snap
            time.sleep(0.05)
        self.fail(f"Timed out waiting for status {expected_prefix!r}; last snapshot: {last}")

    def _click(self, elem_id: str) -> None:
        ok = self.cdp.eval_js(
            f"""(() => {{
                const el = document.getElementById({json.dumps(elem_id)});
                if (!el) return false;
                el.click();
                return true;
            }})()"""
        )
        self.assertTrue(ok, f"Missing element #{elem_id}")

    def test_all_presets_toolbar_shortcuts_and_worker_recovery(self) -> None:
        # 1. Default preset ("Possessives & Traits") auto-compiles & runs on page load
        snap = self._wait_for_status("Verified & executed")
        shot_path = os.environ.get("HR_PG_SCREENSHOT", "")
        if shot_path:
            self.cdp.call(
                "Emulation.setDeviceMetricsOverride",
                {"width": 1280, "height": 1460, "deviceScaleFactor": 1, "mobile": False},
            )
            shot = self.cdp.call("Page.captureScreenshot", {"format": "png"})
            b64_data = str(shot.get("data", ""))
            if b64_data:
                Path(shot_path).write_bytes(base64.b64decode(b64_data))
        out = str(snap["output"])
        self.assertIn("Default bonus (10):", out)
        self.assertIn("40", out)
        self.assertIn("Custom bonus (25):", out)
        self.assertIn("55", out)
        self.assertIn("exit: 95", out)
        self.assertIn("Compile:", str(snap["metrics"]))
        self.assertEqual(
            self.cdp.eval_js("document.getElementById('pg-mascot')?.getAttribute('src') ?? ''"),
            "assets/hr_mascot_notes.svg",
        )

        # 2. Every other preset tab compiles/executes cleanly
        presets = [
            ("pg-tabs-fib", "Verified & executed", ["fib(12) =", "144", "exit: 144"]),
            ("pg-tabs-match", "Verified & executed", ["Packet score:", "136", "exit: 136"]),
            ("pg-tabs-crashout", "Verified & executed", ["Acquired lease:", "7", "Releasing lease:", "exit: 70"]),
            ("pg-tabs-loops", "Verified & executed", ["Primes <= 100:", "25", "exit: 25"]),
        ]
        for tab_id, status_prefix, needles in presets:
            self._click(tab_id)
            res = self._wait_for_status(status_prefix)
            for needle in needles:
                self.assertIn(needle, str(res["output"]), f"{tab_id} missing {needle!r}")

        # 3. Borrow Checker preset rejects mutation while shared borrow `&count` is live
        self._click("pg-tabs-borrow")
        borrow_snap = self._wait_for_status("Rejected")
        self.assertIn("0 B emitted", str(borrow_snap["metrics"]))
        diags = borrow_snap.get("diags")
        self.assertTrue(isinstance(diags, list) and len(diags) >= 1, f"Expected borrow diagnostic: {borrow_snap}")
        self.assertEqual(
            self.cdp.eval_js("document.getElementById('pg-mascot')?.getAttribute('src') ?? ''"),
            "assets/hr_mascot_writeup.svg",
        )

        # 4. Insert == and Insert != toolbar buttons insert canonical operators at caret
        inserted = self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'a  b';
                ed.selectionStart = 2;
                ed.selectionEnd = 2;
                document.getElementById('pg-insert-eq').click();
                const afterEq = ed.value;
                ed.value = 'x  y';
                ed.selectionStart = 2;
                ed.selectionEnd = 2;
                document.getElementById('pg-insert-neq').click();
                return { afterEq, afterNeq: ed.value };
            })()"""
        )
        self.assertEqual(inserted, {"afterEq": "a =_= b", "afterNeq": "x !_= y"})

        # 5. Format button canonically indents unformatted HR-Lang source
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'cook main || ~> d-_-b {uwu}\\ncooked 42 >_<\\n{owo}\\nmain // >_<';
            })()"""
        )
        self._click("pg-fmt-btn")
        fmt_snap = self._wait_for_status("Formatted")
        self.assertIn("    cooked 42 >_<", str(fmt_snap["editor"]))

        # 6. Format syntax error reports line/col diagnostic cleanly without crashing
        self.cdp.eval_js("document.getElementById('pg-editor').value = 'cook broken || {uwu}'")
        self._click("pg-fmt-btn")
        fmt_err = self._wait_for_status("Format error")
        self.assertTrue(len(fmt_err.get("diags", [])) >= 1)

        # 7. Ctrl+Enter keyboard shortcut compiles and executes edited code
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'cook main || ~> d-_-b {uwu} cooked 42 >_< {owo} main // >_<';
                ed.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true }));
            })()"""
        )
        shortcut_snap = self._wait_for_status("Verified & executed")
        self.assertIn("exit: 42", str(shortcut_snap["output"]))

        # 8. Infinite loop cancellation via Stop terminates Web Worker and recovers cleanly
        self.cdp.eval_js(
            """(() => {
                const ed = document.getElementById('pg-editor');
                ed.value = 'cook main || ~> d-_-b {uwu} doomscroll love {uwu} {owo} cooked 0 >_< {owo} main // >_<';
            })()"""
        )
        self._click("pg-run-btn")
        deadline = time.monotonic() + 3.0
        while time.monotonic() < deadline:
            stop_hidden = self.cdp.eval_js("document.getElementById('pg-stop-btn')?.hidden ?? true")
            if stop_hidden is False:
                break
            time.sleep(0.03)
        self._click("pg-stop-btn")
        stopped_snap = self._wait_for_status("Stopped")
        self.assertIn("Execution stopped by user", str(stopped_snap["output"]))

        # Subsequent run spawns a fresh Web Worker and executes cleanly
        self._click("pg-tabs-structs")
        recovered = self._wait_for_status("Verified & executed")
        self.assertIn("exit: 95", str(recovered["output"]))

        # 9. Showcase & Install tabs switch cleanly, and zero console/page errors fired
        self._click("os-tabs-doom")
        doom_src = self.cdp.eval_js("document.getElementById('os-slide-img')?.getAttribute('src') ?? ''")
        self.assertEqual(doom_src, "assets/09_qemu_hr_doom.gif")
        self._click("install-tabs-cargo")
        cargo_snip = self.cdp.eval_js("document.getElementById('install-code')?.textContent ?? ''")
        self.assertIn("cargo install hr-lang", str(cargo_snip))

        bad_events = [
            ev
            for ev in self.cdp.events
            if ev.get("method") == "Runtime.exceptionThrown"
            or (
                ev.get("method") == "Runtime.consoleAPICalled"
                and isinstance(ev.get("params"), dict)
                and ev["params"].get("type") == "error"
            )
            or (
                ev.get("method") == "Log.entryAdded"
                and isinstance(ev.get("params"), dict)
                and isinstance(ev["params"].get("entry"), dict)
                and ev["params"]["entry"].get("level") == "error"
            )
        ]
        self.assertEqual(bad_events, [], f"Browser emitted console/page errors: {bad_events}")


if __name__ == "__main__":
    unittest.main()
