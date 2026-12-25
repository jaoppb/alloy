#!/usr/bin/env python3
"""Runs the #391 scenarios against a running sway and writes numbers and flamegraphs.

usage: python3 -I bench.py ALLOY_BINARY OUTPUT_DIRECTORY [SCENARIO...]

Needs SWAYSOCK, WAYLAND_DISPLAY, `perf`, `inferno-*` on PATH and `pages.py --serve 8391` running.
Each scenario runs three times: CPU use (nothing attached), phase spans, and `perf`.
"""

import json
import os
import pathlib
import re
import socket
import struct
import subprocess
import sys
import time

BASE = "http://127.0.0.1:8391/"
WINDOW = '[shell="xdg_shell"]'
UNITS = {"ns": 1e-6, "µs": 1e-3, "ms": 1.0, "s": 1000.0}


def sway(command):
    """One `RUN_COMMAND` over the i3 IPC socket, fast enough for 125 pointer moves a second."""
    payload = command.encode()
    with socket.socket(socket.AF_UNIX) as connection:
        connection.connect(os.environ["SWAYSOCK"])
        connection.sendall(b"i3-ipc" + struct.pack("=II", len(payload), 0) + payload)
        connection.recv(4096)


def idle(seconds):
    time.sleep(seconds)


def mouse(seconds):
    end, step = time.monotonic() + seconds, 0
    while time.monotonic() < end:
        step += 1
        sway(f"seat - cursor set {300 + step % 200} {250 + step % 150}")
        time.sleep(0.008)


def resize(seconds):
    end, step = time.monotonic() + seconds, 0
    while time.monotonic() < end:
        step += 1
        sway(f"{WINDOW} resize set {700 + step % 10 * 20} {500 + step % 5 * 20}")
        time.sleep(0.05)


# name: (page, seconds to settle before measuring, what happens while measuring, its duration).
# A load scenario settles for 0 s, so the load itself is what is measured.
SCENARIOS = {
    "short-load": ("short.html", 0, idle, 10),
    "medium-load": ("medium.html", 0, idle, 30),
    "text-load": ("text.html", 0, idle, 90),
    "images-load": ("images.html", 0, idle, 30),
    "images-delayed-load": ("images-delayed.html", 0, idle, 30),
    "idle": ("short.html", 8, idle, 30),
    "mouse": ("short.html", 8, mouse, 20),
    "resize-text": ("short.html", 8, resize, 20),
    "resize-images": ("images.html", 20, resize, 20),
}


def cpu_ticks(pid):
    fields = pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def context_switches(pid):
    total = 0
    for status in pathlib.Path(f"/proc/{pid}/task").glob("*/status"):
        total += int(re.search(r"^voluntary_ctxt_switches:\s+(\d+)", status.read_text(), re.M)[1])
    return total


def session(command, scenario, environment=None, log=subprocess.DEVNULL, observe=None):
    page, settle, act, seconds = SCENARIOS[scenario]
    process = subprocess.Popen([*command, BASE + page], env={**os.environ, **(environment or {})},
                               stdout=log, stderr=log)
    try:
        time.sleep(settle)
        start = time.time()
        before = observe and observe(process.pid)
        act(seconds)
        after = observe and observe(process.pid)
        return start, time.time() - start, before, after
    finally:
        sway(f"{WINDOW} kill")
        try:
            process.wait(timeout=180)
        except subprocess.TimeoutExpired:
            process.kill()


def measure_cpu(binary, scenario):
    observe = lambda pid: (cpu_ticks(pid), context_switches(pid))
    _, elapsed, before, after = session([binary], scenario, observe=observe)
    ticks = os.sysconf("SC_CLK_TCK")
    result = {"cpu_percent": round(100 * (after[0] - before[0]) / ticks / elapsed, 2)}
    # Threads come and go while loading or resizing, so their switches only add up when quiet.
    if scenario in ("idle", "mouse"):
        result["wakeups_per_second"] = round((after[1] - before[1]) / elapsed, 1)
    return result


def busy_ms(text):
    number, unit = re.fullmatch(r"([\d.]+)(\D+)", text).groups()
    return float(number) * UNITS[unit]


def measure_phases(binary, scenario, output):
    log = output / f"{scenario}.spans.jsonl"
    environment = {"ALLOY_LOG": "info,alloy::phase=trace", "ALLOY_LOG_FORMAT": "json"}
    with log.open("w") as sink:
        start, elapsed, _, _ = session([binary], scenario, environment, sink)
    durations, relayouts_before = {}, 0
    for line in log.read_text().splitlines():
        event = json.loads(line) if line.startswith("{") else {}
        if event.get("target") != "alloy::phase" or event["fields"].get("message") != "close":
            continue
        stamp = time.strptime(event["timestamp"][:19] + "+0000", "%Y-%m-%dT%H:%M:%S%z")
        seconds = stamp.tm_sec + 60 * stamp.tm_min + 3600 * stamp.tm_hour
        moment = start - start % 86400 + seconds + float("0" + event["timestamp"][19:-1])
        if SCENARIOS[scenario][1] and not start <= moment <= start + elapsed:
            relayouts_before += event["span"]["name"] == "relayout" and moment < start
            continue
        durations.setdefault(event["span"]["name"], []).append(busy_ms(event["fields"]["time.busy"]))
    log.unlink()
    table = {}
    for name, values in durations.items():
        values.sort()
        table[name] = {"count": len(values), "median_ms": round(values[len(values) // 2], 4),
                       "p95_ms": round(values[int(len(values) * 0.95)], 4),
                       "total_ms": round(sum(values), 1)}
    result = {"seconds": round(elapsed, 1), "phases": table}
    if SCENARIOS[scenario][1]:
        # Proof that the page was up: the phases above start at the window.
        result["relayouts_before_window"] = relayouts_before
    return result


def measure_profile(binary, scenario, output):
    data = output / f"{scenario}.perf.data"
    record = ["perf", "record", "-q", "-e", "cpu-clock:u", "-F", "199", "--call-graph", "dwarf,8192",
              "-o", str(data), "--", binary]
    session(record, scenario)
    script = subprocess.run(["perf", "script", "-i", str(data)], capture_output=True, check=True).stdout
    folded = subprocess.run(["inferno-collapse-perf"], input=script, capture_output=True, check=True).stdout
    data.unlink()
    (output / f"{scenario}.folded").write_bytes(folded)
    graph = subprocess.run(["inferno-flamegraph", "--title", f"alloy: {scenario}", "--minwidth", "0.3"],
                           input=folded, capture_output=True, check=True).stdout
    (output / f"{scenario}.svg").write_bytes(graph)


def main():
    binary, output = sys.argv[1], pathlib.Path(sys.argv[2])
    output.mkdir(parents=True, exist_ok=True)
    for scenario in sys.argv[3:] or SCENARIOS:
        result = {"cpu": measure_cpu(binary, scenario), **measure_phases(binary, scenario, output)}
        measure_profile(binary, scenario, output)
        result["load_average"] = os.getloadavg()[0]
        (output / f"{scenario}.json").write_text(json.dumps(result, indent=1) + "\n")
        print(scenario, json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
