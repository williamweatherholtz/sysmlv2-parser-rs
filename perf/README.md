# Performance records

This folder tracks how fast `scanml parse` runs, and how much memory it uses, across parser versions and machines.

| Path | Content |
|---|---|
| `bench.py` | The harness. It uses the Python standard library only. |
| `runs/*.json` | One full record per run. |
| `history.csv` | One row per measured file per run, for trend charts. |
| `runs/*.md` | Records from before the harness. Their provenance is partial. |

## Run

```
python perf/bench.py --build --corpus target/corpus --corpus-name release-15e8a465 --machine-label <name>
python perf/bench.py --build --corpus ../Penumbra --corpus-name penumbra --machine-label <name>
```

Always give `--build`. Cargo then decides from the sources if the binary is current, and the record gets `cargo_build: fresh` or `rebuilt`. Without `--build`, the harness can only compare file times, and it writes a warning.

Use the same `--machine-label` on one machine every time. Put what changed, or other work on the machine at that time, in `--note`.

Other options: `--largest N` (default 6), `--files <path>...`, `--repeat N` (default 3), `--no-full`.

The release corpus is public and fixed, so use it to compare machines. Penumbra is private and changes, so use it to compare parser versions on one machine at one `corpus.manifest_sha256`.

## What a record holds

| Section | Fields |
|---|---|
| `parser` | Commit, branch, commit time, dirty files (`perf/` excluded), source commits after the binary file time, `cargo build` result, binary SHA-256, size and time, `scanml version` output, `[profile]` sections, `.cargo/config.toml`, `RUSTFLAGS` and `CARGO_*` variables, `rustc -vV`, `cargo -V` |
| `machine` | Label, `machine_id` (hash of the host name, so the host name stays private), CPU model, cores, threads, base and current clock, CPU load at the start, RAM total and free, vendor and model, OS and build, power plan, battery state, Defender real-time state, disks (model, media, bus) |
| `corpus` | Name, path relative to this repository, file count, bytes, lines, `manifest_sha256` (over each path, size and SHA-256), its own git commit or `.commit` pin |
| `startup` | Minimum and median wall time of `scanml version` over 10 runs. This is the process start cost. |
| `per_file` | For each chosen file: every wall time, minimum, median, MiB/s, CPU user and kernel time, peak memory, peak memory per input byte, exit code, faults |
| `full_pass` | All files with many files per process: wall time, CPU time, peak memory, MiB/s, files clean and faulted, every fault |
| `warnings` | Dirty source, stale binary, battery power. `INVALID` if the binary changed during the run. |

Peak memory is exact. On Windows the harness reads `PeakWorkingSetSize` from the process handle after exit. On Linux and macOS it reads `ru_maxrss` from `wait4`. Stdout goes to the null device, so the times include building and printing the tree but not writing it to a disk.

## Compare two runs

Compare two rows only if `corpus_manifest` is the same. For a parser change, also keep `machine_id` the same. For a machine change, also keep `binary_sha256` the same, or the parser commit with `--build`.

Expect about ±15 % noise from run to run on a laptop on the Balanced power plan. Shadow.sysml took 6.3 s in one run and 8.1 s in the next on the same binary. Treat a smaller change as noise unless it repeats.

## Before you publish

A record of a private corpus names its files and faults. Keep Penumbra records out of a public repository, or delete their `per_file` paths and `faults` first.
