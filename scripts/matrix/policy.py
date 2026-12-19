"""Black-box check of every policy switch: each key on refuses a probe, off passes it. Run from anywhere with scanml on PATH."""
import subprocess, os, shutil, re, sys, json, tempfile
# Cases live in a temporary directory outside any git repository: the gate
# follows .gitignore in a worktree, so an ignored case folder reads as no file.
ROOT = tempfile.mkdtemp(prefix="scanml-matrix-")
LIB = """library package G {
    part def Thing;
    attribute def Mass :> ScalarValues::Real;
    requirement def Req;
    action def Act;
    connection def Link { end a : Thing; end b : Thing; }
    metadata def Tag;
    enum def Color { red; blue; }
}
"""
BASE = """[dirs]
library = ["library"]
content = ["model"]
append_only = []
[library]
metadata = false
metadata_exceptions = ["G::Tag"]
connections_approved = true
[content]
usages = ["part", "attribute", "item", "port", "action", "requirement", "connection", "occurrence", "use case", "enum", "metadata", ""]
statements = ["satisfy", "then", "first"]
metadata = false
metadata_exceptions = []
typed = true
typed_by_library = true
references = false
imports_from_library = true
requirement_constraint = true
[connections]
untyped = false
typed_by_approved = true
[expressions]
names = true
operators = ["+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">=", "and", "or", "not", "implies", "..", "[", "if"]
functions = []
max_depth = 8
literals_need_units = true
[naming]
definitions = "UpperCamel"
usages = "lowerCamel"
packages = "UpperCamel"
[names]
redefinitions = true
[report]
stop = "never"
[[connection]]
type = "G::Link"
from = "G::Thing"
to = "G::Thing"
"""
def policy(**over):
    lines = BASE.split("\n")
    for k, v in over.items():
        sect, key = k.split(".")
        out, cur, done = [], None, False
        for ln in lines:
            if ln.startswith("["):
                if cur == sect and not done and v is not None:
                    out.append(f"{key} = {v}"); done = True
                cur = ln.strip("[]")
            if cur == sect and ln.startswith(key + " ="):
                if v is not None: out.append(f"{key} = {v}")
                done = True; continue
            out.append(ln)
        if not done and v is not None:
            raise SystemExit(f"section {sect} not found for {key}")
        lines = out
    return "\n".join(lines)
MODEL = "package M {\n    private import G::*;\n    part t : Thing;\n    part u : Thing;\n%s}\n"
def run(name, pol, model, extra_files=None, args=None, lib=LIB):
    d = os.path.join(ROOT, "cases", re.sub(r"[^A-Za-z0-9_-]+", "_", name)); shutil.rmtree(d, ignore_errors=True)
    os.makedirs(os.path.join(d, "library")); os.makedirs(os.path.join(d, "model"))
    open(os.path.join(d, "scanml.toml"), "w", newline="\n").write(pol)
    open(os.path.join(d, "library", "g.sysml"), "w", newline="\n").write(lib)
    open(os.path.join(d, "model", "m.sysml"), "w", newline="\n").write(model)
    for p, t in (extra_files or {}).items():
        os.makedirs(os.path.dirname(os.path.join(d, p)), exist_ok=True)
        open(os.path.join(d, p), "w", newline="\n").write(t)
    r = subprocess.run(["scanml", "check", "--short", "--root", d] + (args or []), capture_output=True, text=True, encoding="utf-8", errors="replace")
    codes = re.findall(r"\[([LSNRX]\d{3})\]", r.stdout + r.stderr)
    return r.returncode, codes, (r.stdout + r.stderr).strip()
rows = []
def case(name, on_pol, off_pol, model, want, extra=None, args=None, lib=LIB, off_must_be_ok=True):
    rc1, c1, out1 = run(name + "-on", on_pol, model, extra, args, lib)
    rc2, c2, out2 = run(name + "-off", off_pol, model, extra, args, lib)
    ok = (want in c1 and rc1 == 1) and ((rc2 == 0 and not c2) if off_must_be_ok else (want not in c2))
    rows.append((name, want, "on:" + ",".join(sorted(set(c1))) or "ok", "off:" + (",".join(sorted(set(c2))) or "ok"), "PASS" if ok else "FAIL"))
    if not ok: print("----", name, "\nON:", out1, "\nOFF:", out2)
B = policy()
case("R001 homes: def under model", B, policy(**{"dirs.content": "[]"}), MODEL % "    part def Extra;\n", "R001", off_must_be_ok=False)
case("R003 typed", B, policy(**{"content.typed": "false"}), MODEL % "    part p;\n", "R003")
case("R004 typed_by_library", policy(**{"dirs.library": "[]"}), policy(**{"dirs.library": "[]", "content.typed_by_library": "false"}), MODEL % "    part def Local;\n    part p : Local;\n", "R004", off_must_be_ok=False)
case("R005 references", B, policy(**{"content.references": "true"}), MODEL % "    ref part r : Thing;\n", "R005")
case("R006 imports_from_library", B, policy(**{"content.imports_from_library": "false"}), "package M {\n    private import G::*;\n    private import N::*;\n    part t : Thing;\n}\n", "R006", extra={"model/n.sysml": "package N {\n    private import G::*;\n    part q : Thing;\n}\n"})
case("R007 requirement_constraint", B, policy(**{"content.requirement_constraint": "false"}), MODEL % "    requirement r : Req;\n", "R007")
case("R008 literals_need_units", B, policy(**{"expressions.literals_need_units": "false"}), MODEL % "    attribute m : Mass = 5;\n", "R008")
case("R009 naming usages", B, policy(**{"naming.usages": '"any"'}), MODEL % "    part BigOne : Thing;\n", "R009")
case("R009 naming definitions", B, policy(**{"naming.definitions": '"any"'}), MODEL % "", "R009", lib=LIB.replace("part def Thing;", "part def Thing;\n    part def small_thing;"))
case("R009 naming packages", B, policy(**{"naming.packages": '"any"'}), "package lower {\n    private import G::*;\n    part t : Thing;\n}\n", "R009")
case("R010 coverage", B + '[[coverage]]\nevery = "G::Req"\nby = "satisfy"\n', B, MODEL % "    requirement r : Req { require constraint { 1[SI::kg] > 0[SI::kg] } }\n", "R010")
case("R011 connections untyped", B, policy(**{"connections.untyped": "true"}), MODEL % "    connect t to u;\n", "R011")
case("R011 connections typed_by_approved", B.replace('type = "G::Link"', 'type = "G::Nope"'), policy(**{"connections.typed_by_approved": "false", "library.connections_approved": "false"}).replace('type = "G::Link"', 'type = "G::Nope"'), MODEL % "    connection l : Link connect t to u;\n", "R011", off_must_be_ok=False)
case("R011 approved end types", B.replace('to = "G::Thing"', 'to = "G::Act"'), B, MODEL % "    connection l : Link connect t to u;\n", "R011")
case("R012 metadata content", B, policy(**{"content.metadata": "true"}), MODEL % "    @Tag;\n", "R012")
case("R012 metadata content exception", B, policy(**{"content.metadata_exceptions": '["G::Tag"]'}), MODEL % "    @Tag;\n", "R012")
case("R012 metadata library", B, policy(**{"library.metadata": "true"}), MODEL % "", "R012", lib=LIB.replace("metadata def Tag;", "metadata def Tag;\n    metadata def Other;"))
case("R012 metadata library exception", B, policy(**{"library.metadata_exceptions": '["G::Tag", "G::Other"]'}), MODEL % "", "R012", lib=LIB.replace("metadata def Tag;", "metadata def Tag;\n    metadata def Other;"))
case("R013 statements", B, policy(**{"content.statements": '["satisfy", "then", "first", "allocate"]'}), MODEL % "    allocate t to u;\n", "R013")
case("R014 expressions operators", B, policy(**{"expressions.operators": '["+", "%", "["]'}), MODEL % "    attribute m : Mass = 5[SI::kg] % 2[SI::kg];\n", "R014")
case("R014 expressions max_depth", policy(**{"expressions.max_depth": "1"}), B, MODEL % "    attribute m : Mass = (1[SI::kg] + (2[SI::kg] + 3[SI::kg]));\n", "R014")
case("R014 expressions functions", policy(**{"expressions.functions": '["RealFunctions::sqrt"]'}), policy(**{"expressions.functions": '["RealFunctions::abs"]'}), MODEL % "    attribute m : Mass = RealFunctions::abs(5[SI::kg]);\n", "R014")
case("R017 quantity_kinds binding", policy(**{"expressions.quantity_kinds": "true"}), B, MODEL % "    attribute m : ISQ::MassValue = 5[SI::s];\n", "R017")
case("R017 quantity_kinds join", policy(**{"expressions.quantity_kinds": "true"}), B, MODEL % "    attribute m : ISQ::MassValue = 5[SI::kg] + 2[SI::s];\n", "R017")
case("R016 usages", policy(**{"content.typed": "false"}), policy(**{"content.typed": "false", "content.usages": '["part", "attribute", "calc", ""]'}), MODEL % "    calc c;\n", "R016")
case("N003 expressions names", B, policy(**{"expressions.names": "false"}), MODEL % "    attribute m : Mass = nope;\n", "N003")
case("N002 names redefinitions", B, policy(**{"names.redefinitions": "false"}), MODEL % "    part v : Thing { :>> nope; }\n", "N003")
case("library connections_approved", B, policy(**{"library.connections_approved": "false"}), MODEL % "", "R011", lib=LIB.replace("metadata def Tag;", "metadata def Tag;\n    connection def Other { end a : Thing; end b : Thing; }"))
print("\n".join("%-42s %-5s %-28s %-28s %s" % r for r in rows))
print("FAILS:", sum(r[4] == "FAIL" for r in rows), "of", len(rows))
