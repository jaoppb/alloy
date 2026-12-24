#!/usr/bin/env python3
"""Input-to-scanout latency of a key typed into the omnibox. Needs root (uinput and tracefs).

usage: sudo python3 -I latency.py ALLOY_PID [SAMPLES] [PREFILL]

PREFILL characters are typed first: every keystroke re-rasters all the omnibox text.

A virtual keyboard presses a key; the kernel trace then gives, on one clock, the press, alloy's
next `sendmsg` (its surface commit) and the next page flip the DRM driver delivered. Focus must be
on the alloy window and nothing else on the output may be changing.
"""

import fcntl
import os
import random
import re
import struct
import sys
import time

TRACING = "/sys/kernel/tracing/"
EV_SYN, EV_KEY, KEY_BACKSPACE, KEY_A, KEY_L, KEY_CTRL = 0, 1, 14, 30, 38, 29
UI_DEV_CREATE, UI_DEV_DESTROY, UI_DEV_SETUP = 0x5501, 0x5502, 0x405C5503
UI_SET_EVBIT, UI_SET_KEYBIT = 0x40045564, 0x40045565
EVENTS = ("events/drm/drm_vblank_event_delivered/", "events/syscalls/sys_enter_sendmsg/")


def put(name, value):
    with open(TRACING + name, "w") as file:
        file.write(value)


def keyboard():
    device = os.open("/dev/uinput", os.O_WRONLY)
    fcntl.ioctl(device, UI_SET_EVBIT, EV_KEY)
    for key in (KEY_BACKSPACE, KEY_A, KEY_L, KEY_CTRL):
        fcntl.ioctl(device, UI_SET_KEYBIT, key)
    fcntl.ioctl(device, UI_DEV_SETUP, struct.pack("HHHH80sI", 3, 1, 1, 1, b"alloy-391", 0))
    fcntl.ioctl(device, UI_DEV_CREATE)
    return device


def emit(device, key, value):
    for kind, code, setting in ((EV_KEY, key, value), (EV_SYN, 0, 0)):
        os.write(device, struct.pack("llHHi", 0, 0, kind, code, setting))


def summary(name, values):
    values = sorted(values)
    at = lambda share: values[min(len(values) - 1, int(len(values) * share))]
    print(f"{name}: n={len(values)} median={at(0.5):.2f} p95={at(0.95):.2f} max={values[-1]:.2f} ms")


def main():
    pid, samples = int(sys.argv[1]), int(sys.argv[2]) if len(sys.argv) > 2 else 200
    with open(TRACING + "trace_clock") as file:
        clock = re.search(r"\[(\S+)\]", file.read())[1]
    prefill = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    device = keyboard()
    try:
        time.sleep(2)
        for key, value in ((KEY_CTRL, 1), (KEY_L, 1), (KEY_L, 0), (KEY_CTRL, 0)):
            emit(device, key, value)
        for _ in range(prefill):
            emit(device, KEY_A, 1)
            emit(device, KEY_A, 0)
            time.sleep(0.05)
        time.sleep(1)
        put("trace_clock", "mono")
        put("trace", "")
        put(EVENTS[1] + "filter", f"common_pid == {pid}")
        for event in EVENTS:
            put(event + "enable", "1")
        put("tracing_on", "1")
        pause = random.Random(391)
        for sample in range(samples):
            key = KEY_BACKSPACE if sample % 2 else KEY_A
            put("trace_marker", "inject")
            emit(device, key, 1)
            time.sleep(0.02)
            emit(device, key, 0)
            time.sleep(pause.uniform(0.1, 0.2))
        with open(TRACING + "trace") as file:
            lines = file.read().splitlines()
    finally:
        for event in EVENTS:
            put(event + "enable", "0")
        put(EVENTS[1] + "filter", "0")
        put("trace_clock", clock)
        put("trace", "")
        fcntl.ioctl(device, UI_DEV_DESTROY)

    commit, flip, pressed, committed = [], [], None, None
    for line in lines:
        found = re.search(r" (\d+\.\d+): (\S+)", line)
        if not found:
            continue
        moment, what = float(found[1]) * 1000, found[2]
        if what.startswith("tracing_mark_write"):
            pressed, committed = moment, None
        elif pressed is not None and what.startswith("sys_sendmsg") and committed is None:
            committed = moment
            commit.append(moment - pressed)
        elif committed is not None and what.startswith("drm_vblank_event_delivered"):
            flip.append(moment - pressed)
            pressed, committed = None, None
    summary("press to commit", commit)
    summary("press to page flip", flip)


if __name__ == "__main__":
    main()
