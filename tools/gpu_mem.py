#!/usr/bin/env python3
"""Đo bộ nhớ GPU (DRM fdinfo) và RSS của một tiến trình theo thời gian."""

import argparse
import glob
import time


def sample(pid):
    clients = {}
    for path in glob.glob(f"/proc/{pid}/fdinfo/*"):
        try:
            with open(path) as handle:
                fields = dict(line.rstrip("\n").split(":", 1) for line in handle if ":" in line)
        except OSError:
            continue
        client = fields.get("drm-client-id")
        if client is None:
            continue
        totals = {"total": 0, "resident": 0}
        for key, value in fields.items():
            for name in totals:
                if key.startswith(f"drm-{name}-"):
                    parts = value.split()
                    scale = {"KiB": 1 / 1024, "MiB": 1, "GiB": 1024}.get(
                        parts[1] if len(parts) > 1 else "", 1 / 1048576)
                    totals[name] += int(parts[0]) * scale
        clients[client.strip()] = totals
    with open(f"/proc/{pid}/status") as handle:
        rss = next(int(line.split()[1]) / 1024 for line in handle if line.startswith("VmRSS"))
    return (
        sum(c["total"] for c in clients.values()),
        sum(c["resident"] for c in clients.values()),
        rss,
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("pid", type=int)
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--every", type=int, default=10)
    parser.add_argument("--label", default="")
    args = parser.parse_args()
    start = time.monotonic()
    while True:
        elapsed = time.monotonic() - start
        total, resident, rss = sample(args.pid)
        print(f"{args.label} t={elapsed:5.0f}s gpu_total={total:8.1f}MiB "
              f"gpu_resident={resident:8.1f}MiB rss={rss:7.1f}MiB", flush=True)
        if elapsed >= args.seconds:
            break
        time.sleep(args.every)


if __name__ == "__main__":
    main()
