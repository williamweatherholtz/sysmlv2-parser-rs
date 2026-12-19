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
**Parents:** W1, W4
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

### W4 Why check quantity kinds when the pilot does not?

**Answer:** A mass bound to seconds is a wrong fact in a value, and the pilot passes it. A value in a requirement is the number the product is built and tested against. The same answer as W1.1, so this branch merges there.
**Sources:** pilot probe `u1.sysml`, 2026-12-19: `attribute m : MassValue = 5[s];` and `attribute x : MassValue = 5[kg] + 2[s];` give no issue, only `attribute z : MassValue = "five";` gives `WARNING 7:5 Bound features should have conforming types`. judgment for "wrong fact".
**Load-bearing phrase:** the pilot passes it
**Parents:** claim
**Status:** accepted, merges into W1.1

```text
Sounds great. Make rationale tree for this idea before implementation.
```

```text
Proceed
```

### W4.1 Why does the pilot pass it?

**Answer:** The pilot checks that a bound value's type conforms to the feature's type. `5[s]` is an invocation of the `[` operator, whose result type is the general `ScalarQuantityValue`, so it conforms to `MassValue` and nothing names the unit's kind at that point. The kind sits one step further: `s` is a `DurationUnit`, `kg` a `MassUnit`, and `MassValue` carries `mRef : MassUnit`.
**Sources:** SI.sysml lines 23 and 24, `attribute <kg> kilogram : MassUnit`, `attribute <s> second : DurationUnit`. ISQBase.sysml line 66, `attribute def MassValue :> ScalarQuantityValue`, lines 60 and 85 for the unit definitions. Quantities.sysml line 45, `mRef`. judgment for the pilot's reason, read from its silence, not from its source.
**Load-bearing phrase:** one step further
**Parents:** W4
**Status:** accepted

```text
Sounds great. Make rationale tree for this idea before implementation.
```

```text
Proceed
```

### W4.1.1 Why may scanml go one step further than the reference?

**Answer:** Grammar and name resolution stay matched to the reference, so a model scanml passes, the pilot passes. The kind check is a policy key, off by default, so no other user of scanml meets it unasked. Stricter under a key is the shape every discipline rule already has, and the owner asked for that shape.
**Sources:** owner, 2026-12-16: "use standard as much as practicable, with the ability to give certain exception ... means of control". README.md, Policy section, every `[content]` and `[expressions]` key with its proving test. `tests/reference.rs`, each pilot probe repeated. judgment for "every discipline rule".
**Load-bearing phrase:** off by default
**Parents:** W4.1
**Status:** accepted

```text
Sounds great. Make rationale tree for this idea before implementation.
```

```text
Proceed
```

### W4.2 Why quantity kinds first and the dimension algebra later?

**Answer:** The kind check reads data the binary already embeds: the unit's type and the value type's `mRef`. It covers `+`, `-`, comparison and binding, and passes `*` and `/` as unknown. The algebra needs the power factors of every derived quantity, such as `lengthPF` with `exponent = 1`, evaluated through expression bodies, and the model holds no formula yet that needs it. Terminal value: time of people.
**Sources:** ISQBase.sysml lines 36 and 37, `QuantityPowerFactor` and `quantityDimension`. logistics-mbse `library/` and `model/` on 2026-12-19, one governance library and one empty decisions package. judgment for the effort order.
**Load-bearing phrase:** passes `*` and `/` as unknown
**Parents:** W4
**Status:** accepted, terminal

```text
Sounds great. Make rationale tree for this idea before implementation.
```

```text
Proceed
```

### W4.2.1 Why pass unknown instead of refusing it?

**Answer:** A refusal the author cannot act on costs their time and teaches them to read the gate as noise. One silent class, named in the README, costs less than a gate the author distrusts. Terminal values: time of people, and trust in the gate, which is what makes the claim hold.
**Sources:** owner, 2026-12-18: "We don't want to fail arbitrarily. We want to detect lapses in our operational domain and call them out as errors". Rust error-handling research, 2026-12-18, principle "one cause, one diagnostic". judgment for the cost comparison.
**Load-bearing phrase:** read the gate as noise
**Parents:** W4.2
**Status:** accepted, terminal

```text
Sounds great. Make rationale tree for this idea before implementation.
```

```text
Proceed
```
