#!/usr/bin/env python3
"""Giả lập iPhone: lắng nghe TCP và phát H.264 + PCM theo giao thức Icam v1."""

import argparse
import json
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time


def make_stream(path, size, fps):
    subprocess.run(
        [
            "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", f"testsrc2=size={size}:rate={fps}:duration=10",
            "-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency",
            "-pix_fmt", "yuv420p", "-b:v", "6M",
            "-x264-params", f"aud=1:keyint={fps * 2}:repeat-headers=1",
            "-f", "h264", path,
        ],
        check=True,
    )


def access_units(data):
    """Tách luồng Annex-B thành từng access unit theo NAL AUD (loại 9)."""
    starts = []
    i = data.find(b"\x00\x00\x01")
    while i != -1:
        if data[i + 3] & 0x1F == 9:
            starts.append(i - 1 if i > 0 and data[i - 1] == 0 else i)
        i = data.find(b"\x00\x00\x01", i + 3)
    ends = starts[1:] + [len(data)]
    units = []
    for a, b in zip(starts, ends):
        au = data[a:b]
        types = set()
        j = au.find(b"\x00\x00\x01")
        while j != -1:
            types.add(au[j + 3] & 0x1F)
            j = au.find(b"\x00\x00\x01", j + 3)
        flags = (1 if 5 in types else 0) | (2 if 7 in types else 0)
        units.append((au, flags))
    return units


def frame(kind, codec, flags, seq, pts_us, payload):
    return struct.pack(">4sBBBBIQI", b"ICAM", 1, kind, codec, flags, seq, pts_us, len(payload)) + payload


def control(seq, message):
    return frame(3, 32, 0, seq, 0, json.dumps(message).encode())


def drain(conn):
    try:
        while conn.recv(4096):
            pass
    except OSError:
        pass


def serve(conn, units, fps):
    threading.Thread(target=drain, args=(conn,), daemon=True).start()
    common = {
        "active_lens": "wide", "preset": "1080p30", "bitrate_bps": 6000000,
        "audio_enabled": True, "audio_mode": "raw", "orientation": "landscape_right",
    }
    conn.sendall(control(1, {"type": "hello", "payload": dict(
        common, device_name="iPhone giả lập", protocol_version=1, app_version="0.1.0",
        available_lenses=["wide"], audio_sample_rate=48000, audio_channels=1)}))
    chunk = bytes(48000 // fps * 2)
    start = time.monotonic()
    n = 0
    while True:
        au, flags = units[n % len(units)]
        pts = n * 1_000_000 // fps
        conn.sendall(frame(1, 1, flags, n + 1, pts, au))
        conn.sendall(frame(2, 16, 0, n + 1, pts, chunk))
        if n % fps == 0:
            conn.sendall(control(n + 2, {"type": "status", "payload": dict(
                common, fps=float(fps), dim_screen=False, focus_exposure_locked=False,
                dropped_frames=0, battery_percent=90)}))
        n += 1
        delay = start + n / fps - time.monotonic()
        if delay > 0:
            time.sleep(delay)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=54399)
    parser.add_argument("--size", default="1920x1080")
    parser.add_argument("--fps", type=int, default=30)
    parser.add_argument("--h264", help="file Annex-B tạm để tạo và phát lặp")
    args = parser.parse_args()

    with tempfile.TemporaryDirectory() as directory:
        path = args.h264 or f"{directory}/stream.h264"
        make_stream(path, args.size, args.fps)
        with open(path, "rb") as source:
            units = access_units(source.read())
    print(f"{len(units)} access units", flush=True)

    server = socket.socket()
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", args.port))
    server.listen()
    while True:
        conn, _ = server.accept()
        print("client kết nối", flush=True)
        try:
            serve(conn, units, args.fps)
        except OSError as err:
            print(f"client ngắt: {err}", flush=True)
        finally:
            conn.close()


if __name__ == "__main__":
    sys.exit(main())
