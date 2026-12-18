# Rationale: scanml

A why ladder for scanml, the SysML v2 parser, name resolver and policy gate. One claim at the root. Each rung asks why of the answer above it. A branch ends at a terminal value: safety of people, law and certification, money, customer trust, time of people. The owner's critique sits under each rung as typed.

## Claim

scanml refuses a model commit that breaks the SysML v2 grammar, its name resolution or the repository's policy, before the commit exists.

**Status:** proposed

## Rungs

### W1 Why refuse before the commit exists?

**Answer:** The model repository is the work surface for items that are not yet in Jama. What sits in it is read by agents and people as true, and a formal Jama item is generated from it. A fault that enters history is reproduced into Jama.
**Sources:** owner, 2026-12-16: "I want to create a sysmlv2 model of our system that can ultimately generate items in Jama for formal approval". README.md of logistics-mbse, folder table. judgment for "read as true".
**Load-bearing phrase:** reproduced into Jama
**Parents:** claim
**Status:** proposed

### W1.1 Why does a fault reproduced into Jama matter?

**Answer:** A Jama item goes to formal approval and into a baseline. An approved wrong item is a requirement the product is built and tested against.
**Sources:** owner, 2026-12-16, logistics-mbse boundary: "Status Approved exists only in Jama". BOK reference/process/process-registry.md, requirements process. judgment for the second sentence.
**Load-bearing phrase:** built and tested against
**Parents:** W1
**Status:** proposed

### W1.1.1 Why does building against a wrong item matter?

**Answer:** Correcting an approved item runs the change process: a change request, re-review, and re-verification of what traced to it. A defect that the wrong item hides is found in test or in the field. Terminal values: money, and for a safety requirement, safety of people.
**Sources:** BOK change management capture, 2026-11-11, QM-06 and QP-12 to QP-15. judgment for the cost order.
**Load-bearing phrase:** found in test or in the field
**Parents:** W1.1
**Status:** proposed, terminal

### W2 Why a parser of our own and not the pilot implementation?

**Answer:** A pre-commit hook runs on every commit on every author's machine, so it must start in milliseconds with nothing installed but one binary. The pilot is Java on Xtext and Eclipse: a JVM start and a tool install per author. A parser of our own also lets the gate hold policy the pilot has no place for.
**Sources:** owner, 2026-12-16: "Let's make a sysmlv2 rust parser first for the hook checks". perf/README.md, process start about 25 ms. SysML-v2-Pilot-Implementation repository, Java and Xtext. judgment for the policy sentence.
**Load-bearing phrase:** start in milliseconds with nothing installed
**Parents:** claim
**Status:** proposed

### W3 Why fix a silently skipped staged file before release?

**Answer:** A gate that passes a file it never read fails open: the author sees `ok` and a fault enters history, which is the event the claim exists to stop. The other release findings reject valid text or admit invalid text, and both are visible to the author. A silent pass is visible to nobody.
**Sources:** panel 2026-12-18, gate critic and robustness critic, repro `git ls-files` quoting `model/Modèle.sysml`, `scanml check --staged` prints `ok: 1 files`. owner, 2026-12-18: "We want to detect lapses in our operational domain and call them out as errors".
**Load-bearing phrase:** fails open
**Parents:** claim
**Status:** proposed
