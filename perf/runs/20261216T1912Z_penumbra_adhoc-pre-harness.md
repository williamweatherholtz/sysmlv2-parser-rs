# Ad hoc Penumbra run before the harness (2026-12-16, about 19:12Z)

This run came before `perf/bench.py`, so its provenance is partial. Do not use it as a trend point. This file keeps it only as evidence of the first check.

## Provenance

| Item | Value |
|---|---|
| Binary | `target/release/sysml.exe`, built 2026-12-16 12:12:14 -0700, 906 752 bytes |
| Binary SHA-256 | Not captured. A later build replaced the file. |
| Parser commit | Unknown. The build came after `304267e` and before `a30da6b`, from a working tree with uncommitted changes. |
| Machine | Surface Laptop Studio 2, i7-13800H, 64 GB, NVMe SSD, Windows 11 Enterprise 10.0.26200, Balanced power plan, on AC power |
| Corpus | `../Penumbra`, 1 383 `.sysml` files, 711.5 MB, 5 022 238 lines, `node_modules` excluded. No manifest hash. |
| Timer | Git Bash `date +%s%N` around each process. A Git Bash process start costs about 90 ms, and that cost is in the times. |
| Memory | A side PowerShell process polled `PeakWorkingSet64` every 15 ms. A short spike may not show. |

## Results

Parse faults (2 files, both real errors in the model files):

- `.engine/schema/penumbra/qms.sysml:31:30: expected a name, found ":"`. `references` is a reserved word.
- `logs/408-sysml/check.sysml:3:5: unexpected "part" after a usage`. This file is a deliberate broken probe.

| File | Size | Best of 3 | Throughput | Peak working set |
|---|---|---|---|---|
| 1001-microkernel-hexagonal-core.sysml | < 1 KB | 91 ms | (process start only) | - |
| Categories.sysml | 1.6 MB | 242 ms | 6.7 MB/s | 40 MB |
| VERTC.sysml | 6.5 MB | 380 ms | 17 MB/s | 70 MB |
| ReviewHistory.sysml | 16.3 MB | 1 205 ms | 13.5 MB/s | 262 MB |
| TSTRN.sysml | 125 MB | 3 530 ms | 35.5 MB/s | 973 MB |
| Shadow.sysml | 206 MB | 6 383 ms | 32 MB/s | 1 651 MB |

Whole corpus: one process per file took 114.6 s. Five processes with many files each took 35.9 s.
