"""Black-box check of the command line: exit codes, flags, [report], --staged, append-only, explain. Run from anywhere with scanml on PATH."""
import subprocess, os, shutil, re, tempfile
# Cases live in a temporary directory outside any git repository: the gate
# follows .gitignore in a worktree, so an ignored case folder reads as no file.
ROOT = tempfile.mkdtemp(prefix="scanml-matrix-")
def sh(args, cwd=None, inp=None):
    r = subprocess.run(args, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace", input=inp)
    return r.returncode, (r.stdout + r.stderr)
def mk(name, files):
    d = os.path.join(ROOT, "flag_cases", name); shutil.rmtree(d, ignore_errors=True)
    for p, t in files.items():
        os.makedirs(os.path.dirname(os.path.join(d, p)), exist_ok=True)
        open(os.path.join(d, p), "w", newline="\n").write(t)
    return d
LIB = 'library package G {\n    part def Thing;\n}\n'
POL = '[dirs]\nlibrary = ["library"]\ncontent = ["model"]\nappend_only = ["model/decisions.sysml"]\n'
rows = []
def row(name, ok, detail): rows.append((name, "PASS" if ok else "FAIL", detail))
# 1 exit codes: 0 clean, 1 faults, 2 config
d = mk("exit0", {"scanml.toml": POL, "library/g.sysml": LIB, "model/m.sysml": "package M { private import G::*; part t : Thing; }\n"})
rc, out = sh(["scanml", "check", "--root", d]); row("exit 0 on a clean repository", rc == 0 and "ok: 2 files" in out, out.strip())
d = mk("exit1", {"scanml.toml": POL, "library/g.sysml": LIB, "model/m.sysml": "package M { private import G::*; part t : Nope; }\n"})
rc, out = sh(["scanml", "check", "--root", d]); row("exit 1 on a fault", rc == 1 and "N003" in out, re.findall(r"\[N\d+\][^\n]*", out))
d = mk("exit2", {"scanml.toml": POL + "[content]\nbogus = true\n", "library/g.sysml": LIB, "model/m.sysml": "package M {}\n"})
rc, out = sh(["scanml", "check", "--root", d]); row("exit 2 on an unknown policy key", rc == 2 and "X002" in out and "bogus" in out, re.findall(r"\[X\d+\][^\n]*", out))
d = mk("nodir", {"scanml.toml": POL.replace('"model"', '"modle"'), "library/g.sysml": LIB, "model/m.sysml": "package M {}\n"})
rc, out = sh(["scanml", "check", "--root", d]); row("exit 2 on a [dirs] entry that is not there", rc == 2 and "X002" in out, re.findall(r"\[X\d+\][^\n]*", out))
d = mk("nopolicy", {"library/g.sysml": LIB, "model/m.sysml": "package M {}\n"})
rc, out = sh(["scanml", "check", "--root", d]); row("missing scanml.toml", rc == 2, out.strip()[:120])
# 2 --policy
d = mk("altpolicy", {"scanml.toml": POL, "strict.toml": POL + "[content]\ntyped = true\n", "library/g.sysml": LIB, "model/m.sysml": "package M { private import G::*; part t; }\n"})
rc1, o1 = sh(["scanml", "check", "--root", d]); rc2, o2 = sh(["scanml", "check", "--root", d, "--policy", os.path.join(d, "strict.toml")])
row("--policy picks another file", rc1 == 0 and rc2 == 1 and "R003" in o2, f"default rc={rc1}, strict rc={rc2}")
# 3 --root from another cwd
rc, out = sh(["scanml", "check", "--root", d], cwd=ROOT); row("--root works from another directory", rc == 0, out.strip())
# 4 --short vs long
d = mk("short", {"scanml.toml": POL, "library/g.sysml": LIB, "model/m.sysml": "package M { private import G::*; part t : Nope; }\n"})
rc, long = sh(["scanml", "check", "--root", d]); rc, short = sh(["scanml", "check", "--short", "--root", d])
row("--short drops the source excerpt", "^^^" in long and "^^^" not in short and "[N003]" in short, f"long {len(long.splitlines())} lines, short {len(short.splitlines())}")
# 5 [report] stop
m = "package M { private import G::*; part a : Nope1; part b : Nope2; part c : Nope3; }\n"
d = mk("stopnever", {"scanml.toml": POL + '[report]\nstop = "never"\n', "library/g.sysml": LIB, "model/m.sysml": m})
rc, o1 = sh(["scanml", "check", "--short", "--root", d])
d = mk("stopfirst", {"scanml.toml": POL + '[report]\nstop = "first"\n', "library/g.sysml": LIB, "model/m.sysml": m})
rc, o2 = sh(["scanml", "check", "--short", "--root", d])
row("[report] stop never reports all, first reports one", o1.count("[N003]") == 3 and o2.count("[N003]") == 1, f"never={o1.count('[N003]')} first={o2.count('[N003]')}")
d = mk("stopbad", {"scanml.toml": POL + '[report]\nstop = "sometimes"\n', "library/g.sysml": LIB, "model/m.sysml": m})
rc, o3 = sh(["scanml", "check", "--short", "--root", d]); row("[report] stop with a bad value is X002", rc == 2 and "X002" in o3, re.findall(r"\[X\d+\][^\n]*", o3)[:1])
# 6 max_bytes
big = "package M { private import G::*;\n" + "    part t : Thing;\n" * 200 + "}\n"
d = mk("maxbytes", {"scanml.toml": POL + "[report]\nmax_bytes = 1000\n", "library/g.sysml": LIB, "model/m.sysml": big})
rc, out = sh(["scanml", "check", "--short", "--root", d]); row("[report] max_bytes refuses a file over the bound", rc != 0 and ("X001" in out or "X002" in out), re.findall(r"\[X\d+\][^\n]*", out)[:1] or out.strip()[:100])
d = mk("maxbytes_ok", {"scanml.toml": POL + "[report]\nmax_bytes = 100000\n", "library/g.sysml": LIB, "model/m.sysml": big})
rc, out = sh(["scanml", "check", "--short", "--root", d]); row("[report] max_bytes passes a file under the bound", rc == 0, out.strip())
# 7 --staged, append_only, policy from index
d = mk("staged", {"scanml.toml": POL, "library/g.sysml": LIB, "model/m.sysml": "package M { private import G::*; part t : Thing; }\n", "model/decisions.sysml": "package Decisions {\n    private import G::*;\n    part d1 : Thing;\n    part d2 : Thing;\n}\n"})
sh(["git", "init", "-q", "-b", "main"], cwd=d); sh(["git", "add", "-A"], cwd=d); sh(["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "base"], cwd=d)
open(os.path.join(d, "model", "decisions.sysml"), "w", newline="\n").write("package Decisions {\n    private import G::*;\n    part d1 : Thing;\n}\n")
rc_unstaged, o_unstaged = sh(["scanml", "check", "--short", "--staged", "--root", d])
sh(["git", "add", "-A"], cwd=d)
rc, out = sh(["scanml", "check", "--short", "--staged", "--root", d])
row("--staged sees only the index: unstaged removal passes", rc_unstaged == 0, o_unstaged.strip())
row("--staged append_only refuses a removed line", rc == 1 and "R015" in out, re.findall(r"\[R015\][^\n]*", out))
open(os.path.join(d, "scanml.toml"), "w", newline="\n").write(POL.replace('append_only = ["model/decisions.sysml"]', 'append_only = []'))
rc, out = sh(["scanml", "check", "--short", "--staged", "--root", d])
row("--staged reads the policy from the index, not the worktree", rc == 1 and "R015" in out, "lax worktree policy ignored" if rc == 1 else out.strip())
sh(["git", "add", "scanml.toml"], cwd=d)
rc, out = sh(["scanml", "check", "--short", "--staged", "--root", d])
row("--staged with the lax policy staged passes", rc == 0, out.strip())
rc, out = sh(["scanml", "check", "--short", "--root", d])
row("worktree mode ignores the diff and passes", rc == 0, out.strip())
# 8 resolve flags
f = os.path.join(mk("resolve", {"m.sysml": "package M { attribute m : ISQ::MassValue; part v { :>> nope; } }\n"}), "m.sysml")
rc1, o1 = sh(["scanml", "resolve", "--short", f]); rc2, o2 = sh(["scanml", "resolve", "--short", "--no-stdlib", f]); rc3, o3 = sh(["scanml", "resolve", "--short", "--no-redefinitions", f])
row("resolve: stdlib on, redefinitions on", "N003" in o1 and "N001" not in o1, re.findall(r"\[N\d+\][^\n]*", o1))
row("resolve --no-stdlib: a standard root passes unchecked, other names still checked", "ISQ" not in o2 and "N003" in o2, re.findall(r"\[N\d+\][^\n]*", o2))
row("resolve --no-redefinitions: :>> nope passes", rc3 == 0, o3.strip())
rc, out = sh(["scanml", "parse", f]); row("parse ignores names", rc == 0, out.strip()[:60])
# 9 explain every code
codes = ["L001","L002","L003","L004","L005","S001","S002","S003","S004","S005","S006","S007","S008","S009","N001","N002","N003","N004","N005","N006","R001","R002","R003","R004","R005","R006","R007","R008","R009","R010","R011","R012","R013","R014","R015","R016","R017","X001","X002"]
bad = [c for c in codes if sh(["scanml", "explain", c])[0] != 0 or len(sh(["scanml", "explain", c])[1]) < 80]
row("explain answers every code", not bad, f"{len(codes)} codes, no entry for {bad}" if bad else f"{len(codes)} codes")
rc, out = sh(["scanml", "explain", "Z999"]); row("explain refuses an unknown code", rc != 0, out.strip()[:80])
rc, out = sh(["scanml", "explain"]); row("explain with no code lists all", rc == 0 and all(c in out for c in codes), f"{sum(c in out for c in codes)} of {len(codes)} listed")
rc, out = sh(["scanml", "version"]); row("version", re.fullmatch(r"scanml \d+\.\d+\.\d+", out.strip()) is not None, out.strip())
rc, out = sh(["scanml", "--version"]); row("--version", re.search(r"\d+\.\d+\.\d+", out) is not None, out.strip())
rc, out = sh(["scanml", "bogus"]); row("unknown command is refused with usage", rc != 0 and "usage" in out, f"rc={rc}")
for n, s, dtl in rows: print("%-60s %s  %s" % (n, s, dtl))
print("FAILS:", sum(r[1] == "FAIL" for r in rows), "of", len(rows))
