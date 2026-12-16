#!/usr/bin/env python3
"""Measure `scanml parse` on a corpus and record the result with its full provenance.

One run writes one JSON record to perf/runs/ and appends one row per measured
file to perf/history.csv. A record holds what is needed to compare two runs:
the parser commit and binary hash, the toolchain, the machine, and a content
hash of the corpus.

Usage:
    python perf/bench.py --corpus <dir> --corpus-name <name> [options]

Only the Python standard library is used. Peak memory comes from the
operating system after the child exits (Windows: GetProcessMemoryInfo on the
process handle; Linux and macOS: wait4 rusage), so no sample is missed.
"""

from __future__ import annotations

import argparse
import csv
import datetime as dt
import hashlib
import json
import os
import platform
import re
import socket
import statistics
import subprocess
import sys
import time
from pathlib import Path

SCHEMA = 1
REPO = Path(__file__).resolve().parent.parent
PERF = REPO / "perf"
EXTS = (".sysml", ".kerml")
SKIP_DIRS = {".git", "node_modules", "target"}
FAULT = re.compile(r"^(?P<file>.+?):(?P<line>\d+):(?P<col>\d+): (?P<msg>.*)$")
CMDLINE_BUDGET = 24000  # Windows limit is 32767 characters; stay below it.
IS_WIN = sys.platform == "win32"


# ---------------------------------------------------------------- utilities

def sh(args: list[str], cwd: Path | None = None) -> str:
    """Run a command and return stripped stdout, or "" on any failure."""
    try:
        r = subprocess.run(args, cwd=cwd, capture_output=True, text=True, timeout=120)
        return r.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def utc_now() -> str:
    return dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def portable(p: Path) -> str:
    """Path relative to the parser repo, so a record holds no user name."""
    try:
        return Path(os.path.relpath(p, REPO)).as_posix()
    except ValueError:  # other drive on Windows
        return p.name


def iso_mtime(p: Path) -> str:
    return dt.datetime.fromtimestamp(p.stat().st_mtime, dt.timezone.utc).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )


# ---------------------------------------------------- child process metrics

if IS_WIN:
    import ctypes
    from ctypes import wintypes

    class _PMC(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD),
            ("PageFaultCount", wintypes.DWORD),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
        ]

    _psapi = ctypes.WinDLL("psapi")
    _k32 = ctypes.WinDLL("kernel32")
    _psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PMC), wintypes.DWORD]
    _k32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4

    def _ft(ft: wintypes.FILETIME) -> float:
        return ((ft.dwHighDateTime << 32) | ft.dwLowDateTime) / 1e4  # 100 ns -> ms


def run_measured(args: list[str], cwd: Path) -> dict:
    """Run one child with stdout discarded. Return wall, CPU, peak memory, exit, stderr."""
    t0 = time.perf_counter()
    proc = subprocess.Popen(args, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    if IS_WIN:
        _, err = proc.communicate()
        wall = (time.perf_counter() - t0) * 1000
        h = wintypes.HANDLE(int(proc._handle))  # noqa: SLF001 - handle stays valid until Popen is freed
        pmc = _PMC()
        pmc.cb = ctypes.sizeof(_PMC)
        _psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb)
        c, e, k, u = (wintypes.FILETIME() for _ in range(4))
        _k32.GetProcessTimes(h, ctypes.byref(c), ctypes.byref(e), ctypes.byref(k), ctypes.byref(u))
        peak, user, kern = pmc.PeakWorkingSetSize, _ft(u), _ft(k)
        code = proc.returncode
    else:
        err = proc.stderr.read() if proc.stderr else b""
        _, status, ru = os.wait4(proc.pid, 0)
        wall = (time.perf_counter() - t0) * 1000
        proc.returncode = code = os.waitstatus_to_exitcode(status)
        scale = 1 if sys.platform == "darwin" else 1024  # ru_maxrss: bytes on macOS, KiB on Linux
        peak, user, kern = ru.ru_maxrss * scale, ru.ru_utime * 1000, ru.ru_stime * 1000
    return {
        "wall_ms": round(wall, 2),
        "cpu_user_ms": round(user, 2),
        "cpu_kernel_ms": round(kern, 2),
        "peak_rss_bytes": int(peak),
        "exit": code,
        "stderr": err.decode("utf-8", "replace"),
    }


# ------------------------------------------------------------- provenance

def parser_info(binary: Path) -> dict:
    head = sh(["git", "rev-parse", "HEAD"], REPO)
    # perf/ holds this harness and its records; it never changes the binary.
    dirty = [l for l in sh(["git", "status", "--porcelain"], REPO).splitlines()
             if l and not l[3:].startswith("perf/")]
    built = iso_mtime(binary)
    src = ["src", "verified", "Cargo.toml", "Cargo.lock", "build.rs"]
    src_since_build = sh(["git", "log", "--format=%h %cI %s", f"--since={built}", "--", *src], REPO).splitlines()
    src_dirty = [l for l in dirty if l[3:].split("/")[0] in src]
    head_time = sh(["git", "log", "-1", "--format=%cI"], REPO)
    cargo_toml = (REPO / "Cargo.toml").read_text(encoding="utf-8")
    profiles = "\n".join(
        b for b in re.split(r"(?m)^(?=\[)", cargo_toml) if b.startswith("[profile")
    )
    cfg = REPO / ".cargo" / "config.toml"
    return {
        "repo_commit": head,
        "repo_branch": sh(["git", "rev-parse", "--abbrev-ref", "HEAD"], REPO),
        "repo_commit_time": head_time,
        "repo_dirty": dirty,
        "source_commits_after_binary": src_since_build,
        "source_dirty": src_dirty,
        "version_output": sh([str(binary), "version"]),
        "binary_path": portable(binary),
        "binary_sha256": sha256_file(binary),
        "binary_bytes": binary.stat().st_size,
        "binary_mtime_utc": iso_mtime(binary),
        "cargo_profiles": profiles or "(none: cargo defaults)",
        "cargo_config": cfg.read_text(encoding="utf-8") if cfg.exists() else None,
        "env": {k: v for k, v in os.environ.items() if k.startswith(("RUSTFLAGS", "CARGO_PROFILE", "CARGO_BUILD"))},
        "rustc": sh(["rustc", "-vV"]),
        "cargo": sh(["cargo", "-V"]),
    }


WIN_MACHINE_PS = r"""
$ErrorActionPreference='SilentlyContinue'
$cpu=Get-CimInstance Win32_Processor | Select-Object -First 1
$cs=Get-CimInstance Win32_ComputerSystem
$os=Get-CimInstance Win32_OperatingSystem
$bat=Get-CimInstance Win32_Battery | Select-Object -First 1
$mp=Get-MpComputerStatus
$disks=Get-PhysicalDisk | ForEach-Object { @{name=$_.FriendlyName; media=[string]$_.MediaType; bus=[string]$_.BusType; size_bytes=$_.Size} }
[ordered]@{
 cpu_model=$cpu.Name.Trim(); cpu_cores=$cpu.NumberOfCores; cpu_logical=$cpu.NumberOfLogicalProcessors;
 cpu_max_mhz=$cpu.MaxClockSpeed; cpu_current_mhz=$cpu.CurrentClockSpeed; cpu_load_pct=$cpu.LoadPercentage;
 ram_bytes=$cs.TotalPhysicalMemory; ram_free_bytes=[int64]$os.FreePhysicalMemory*1024;
 vendor=$cs.Manufacturer; model=$cs.Model;
 os_caption=$os.Caption; os_version=$os.Version; os_build=$os.BuildNumber;
 power_plan=(powercfg /getactivescheme) -join ' ';
 on_battery=[bool]($bat -and $bat.BatteryStatus -eq 1); battery_pct=$bat.EstimatedChargeRemaining;
 defender_realtime=$mp.RealTimeProtectionEnabled;
 disks=@($disks)
} | ConvertTo-Json -Depth 4 -Compress
"""


def machine_info(label: str | None, corpus: Path) -> dict:
    host = socket.gethostname()
    info: dict = {
        "label": label or "unlabeled",
        # Stable id that does not publish the host name.
        "machine_id": hashlib.sha256(f"{host}|{platform.machine()}".encode()).hexdigest()[:12],
        "platform": platform.platform(),
        "arch": platform.machine(),
        "python": platform.python_version(),
        "logical_cpus": os.cpu_count(),
    }
    if IS_WIN:
        out = sh(["powershell", "-NoProfile", "-Command", WIN_MACHINE_PS])
        try:
            info.update(json.loads(out))
        except json.JSONDecodeError:
            info["probe_error"] = out[:500]
        info["corpus_volume"] = str(corpus.drive)
    elif sys.platform == "darwin":
        for k, key in (("cpu_model", "machdep.cpu.brand_string"), ("ram_bytes", "hw.memsize"),
                       ("cpu_cores", "hw.physicalcpu")):
            info[k] = sh(["sysctl", "-n", key])
        info["os_version"] = sh(["sw_vers", "-productVersion"])
    else:
        cpuinfo = Path("/proc/cpuinfo").read_text(errors="replace") if Path("/proc/cpuinfo").exists() else ""
        m = re.search(r"model name\s*:\s*(.*)", cpuinfo)
        info["cpu_model"] = m.group(1) if m else ""
        meminfo = Path("/proc/meminfo").read_text() if Path("/proc/meminfo").exists() else ""
        m = re.search(r"MemTotal:\s*(\d+)", meminfo)
        info["ram_bytes"] = int(m.group(1)) * 1024 if m else None
        info["governor"] = sh(["cat", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"])
        info["load_avg"] = os.getloadavg()
        info["corpus_device"] = sh(["df", "--output=source", str(corpus)]).splitlines()[-1:]
    return info


def corpus_manifest(root: Path) -> tuple[dict, list[dict]]:
    files = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
        for name in sorted(filenames):
            if name.endswith(EXTS):
                p = Path(dirpath) / name
                data = p.read_bytes()
                files.append({
                    "path": p.relative_to(root).as_posix(),
                    "bytes": len(data),
                    "lines": data.count(b"\n"),
                    "sha256": hashlib.sha256(data).hexdigest(),
                })
    files.sort(key=lambda f: f["path"])
    mh = hashlib.sha256()
    for f in files:
        mh.update(f"{f['path']}\t{f['bytes']}\t{f['sha256']}\n".encode())
    # A corpus inside another repository's ignored folder (target/corpus) has no
    # commit of its own: take a .commit file if present, never the outer HEAD.
    top = sh(["git", "rev-parse", "--show-toplevel"], root)
    own = bool(top) and Path(top).resolve() == root
    git_head = sh(["git", "rev-parse", "HEAD"], root) if own else ""
    pin = root / ".commit"
    summary = {
        "root": portable(root),
        "manifest_sha256": mh.hexdigest(),
        "files": len(files),
        "bytes": sum(f["bytes"] for f in files),
        "lines": sum(f["lines"] for f in files),
        "git_commit": git_head or None,
        "pinned_commit": pin.read_text().strip() if pin.exists() else None,
        "git_dirty_entries": len(sh(["git", "status", "--porcelain"], root).splitlines()) if git_head else None,
    }
    return summary, files


# ------------------------------------------------------------- benchmarks

def startup(binary: Path, n: int) -> dict:
    walls = [run_measured([str(binary), "version"], REPO)["wall_ms"] for _ in range(n)]
    return {"runs": n, "min_ms": min(walls), "median_ms": statistics.median(walls)}


def faults_from(stderr: str) -> list[dict]:
    out = []
    for line in stderr.splitlines():
        m = FAULT.match(line)
        if m:
            out.append({"file": m["file"].replace("\\", "/"), "line": int(m["line"]),
                        "col": int(m["col"]), "message": m["msg"]})
        elif line.strip():
            out.append({"file": None, "line": 0, "col": 0, "message": line})
    return out


def per_file(binary: Path, root: Path, entries: list[dict], repeat: int) -> list[dict]:
    rows = []
    for f in entries:
        runs = [run_measured([str(binary), "parse", f["path"]], root) for _ in range(repeat)]
        walls = [r["wall_ms"] for r in runs]
        best = min(walls)
        mib = f["bytes"] / 2**20
        rows.append({
            "path": f["path"], "bytes": f["bytes"], "lines": f["lines"], "sha256": f["sha256"],
            "repeat": repeat, "wall_ms": walls, "wall_min_ms": best,
            "wall_median_ms": statistics.median(walls),
            "mib_per_s": round(mib / (best / 1000), 2) if best > 0 else None,
            "cpu_user_ms_min": min(r["cpu_user_ms"] for r in runs),
            "cpu_kernel_ms_min": min(r["cpu_kernel_ms"] for r in runs),
            "peak_rss_bytes_max": max(r["peak_rss_bytes"] for r in runs),
            "peak_rss_per_input_byte": round(max(r["peak_rss_bytes"] for r in runs) / f["bytes"], 2) if f["bytes"] else None,
            "exit": runs[-1]["exit"],
            "faults": faults_from(runs[-1]["stderr"]),
        })
        print(f"  {f['path']}: {best:.0f} ms, {rows[-1]['peak_rss_bytes_max'] / 2**20:.0f} MiB", flush=True)
    return rows


def full_pass(binary: Path, root: Path, entries: list[dict]) -> dict:
    """Parse every file, many per process, and collect every fault."""
    batches, cur, size = [], [], 0
    for f in entries:
        if cur and size + len(f["path"]) + 3 > CMDLINE_BUDGET:
            batches.append(cur)
            cur, size = [], 0
        cur.append(f["path"])
        size += len(f["path"]) + 3
    if cur:
        batches.append(cur)
    t0 = time.perf_counter()
    results = [run_measured([str(binary), "parse", *b], root) for b in batches]
    wall = (time.perf_counter() - t0) * 1000
    faults = [x for r in results for x in faults_from(r["stderr"])]
    faulted = sorted({x["file"] for x in faults if x["file"]})
    total = sum(f["bytes"] for f in entries)
    return {
        "processes": len(batches),
        "wall_ms": round(wall, 1),
        "cpu_user_ms": round(sum(r["cpu_user_ms"] for r in results), 1),
        "cpu_kernel_ms": round(sum(r["cpu_kernel_ms"] for r in results), 1),
        "peak_rss_bytes_max": max(r["peak_rss_bytes"] for r in results),
        "mib_per_s": round(total / 2**20 / (wall / 1000), 2),
        "files_ok": len(entries) - len(faulted),
        "files_faulted": len(faulted),
        "faults": faults,
    }


# ------------------------------------------------------------------- main

def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--corpus", required=True, type=Path, help="directory to scan for .sysml and .kerml files")
    ap.add_argument("--corpus-name", required=True, help="short stable name, e.g. penumbra or release-15e8a465")
    ap.add_argument("--binary", type=Path, default=REPO / "target" / "release" / ("scanml.exe" if IS_WIN else "scanml"))
    ap.add_argument("--build", action="store_true", help="run cargo build --release first")
    ap.add_argument("--largest", type=int, default=6, help="time the N largest files one by one")
    ap.add_argument("--files", nargs="*", default=[], help="more corpus-relative files to time one by one")
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--no-full", action="store_true", help="skip the pass over every file")
    ap.add_argument("--machine-label", help="human name for this machine (default: host name)")
    ap.add_argument("--note", default="", help="free text: what changed, what else was running")
    a = ap.parse_args()

    root = a.corpus.resolve()
    built_by_harness = None
    if a.build:
        # cargo decides freshness from the sources, so after this the binary
        # matches the working tree; mtime alone cannot show that.
        r = subprocess.run(["cargo", "build", "--release", "--message-format=json"],
                           cwd=REPO, check=True, capture_output=True, text=True)
        for line in r.stdout.splitlines():
            try:
                m = json.loads(line)
            except json.JSONDecodeError:
                continue
            if m.get("reason") == "compiler-artifact" and m.get("executable"):
                built_by_harness = "fresh" if m.get("fresh") else "rebuilt"
    binary = a.binary.resolve()

    print("provenance ...", flush=True)
    started = utc_now()
    parser = parser_info(binary)
    machine = machine_info(a.machine_label, root)
    print("corpus manifest ...", flush=True)
    corpus, entries = corpus_manifest(root)
    corpus["name"] = a.corpus_name
    parser["cargo_build"] = built_by_harness or "not run (--build not given)"

    warnings = []
    if parser["source_dirty"]:
        warnings.append("parser source is dirty: the binary may not match repo_commit")
    if not built_by_harness and parser["source_commits_after_binary"]:
        warnings.append("source commits are newer than the binary file: it may not match repo_commit; use --build")
    if machine.get("on_battery"):
        warnings.append("machine is on battery: clocks may be throttled")

    by_path = {f["path"]: f for f in entries}
    pick = sorted(entries, key=lambda f: f["bytes"], reverse=True)[: a.largest]
    pick += [by_path[p] for p in a.files if p in by_path and by_path[p] not in pick]
    pick.sort(key=lambda f: f["bytes"])

    print("startup ...", flush=True)
    start = startup(binary, 10)
    print("per-file ...", flush=True)
    files = per_file(binary, root, pick, a.repeat)
    full = None
    if not a.no_full:
        print("full pass ...", flush=True)
        full = full_pass(binary, root, entries)

    if sha256_file(binary) != parser["binary_sha256"]:
        warnings.append("INVALID: the binary changed during the run")

    record = {
        "schema": SCHEMA, "started_utc": started, "finished_utc": utc_now(), "note": a.note,
        "method": {
            "stdout": "discarded (DEVNULL); timing covers read, parse, tree print",
            "wall": "time.perf_counter around process spawn and exit",
            "peak_memory": "GetProcessMemoryInfo PeakWorkingSetSize (Windows) / wait4 ru_maxrss (Unix)",
            "repeat": a.repeat, "startup_runs": 10, "cmdline_budget": CMDLINE_BUDGET,
            "skip_dirs": sorted(SKIP_DIRS),
        },
        "parser": parser, "machine": machine, "corpus": corpus,
        "startup": start, "per_file": files, "full_pass": full, "warnings": warnings,
    }

    runs = PERF / "runs"
    runs.mkdir(parents=True, exist_ok=True)
    stamp = started.replace(":", "").replace("-", "")
    out = runs / f"{stamp}_{a.corpus_name}_{machine['machine_id']}_{parser['repo_commit'][:7]}.json"
    out.write_text(json.dumps(record, indent=2), encoding="utf-8")

    hist = PERF / "history.csv"
    cols = ["started_utc", "machine_label", "machine_id", "cpu_model", "parser_commit", "parser_dirty",
            "binary_sha256", "corpus", "corpus_manifest", "file", "bytes", "wall_min_ms", "mib_per_s",
            "peak_rss_mib", "exit", "valid"]
    new = not hist.exists()
    valid = not any(w.startswith("INVALID") for w in warnings)
    with hist.open("a", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        if new:
            w.writerow(cols)
        common = [started, machine["label"], machine["machine_id"], machine.get("cpu_model", ""),
                  parser["repo_commit"][:12], bool(parser["repo_dirty"]), parser["binary_sha256"][:16],
                  a.corpus_name, corpus["manifest_sha256"][:16]]
        for f in files:
            w.writerow(common + [f["path"], f["bytes"], f["wall_min_ms"], f["mib_per_s"],
                                 round(f["peak_rss_bytes_max"] / 2**20, 1), f["exit"], valid])
        if full:
            w.writerow(common + ["<full pass>", corpus["bytes"], full["wall_ms"], full["mib_per_s"],
                                 round(full["peak_rss_bytes_max"] / 2**20, 1),
                                 f"{full['files_faulted']} faulted", valid])

    print(f"wrote {out.relative_to(REPO)}")
    for x in warnings:
        print(f"warning: {x}")
    return 0 if valid else 1


if __name__ == "__main__":
    sys.exit(main())
