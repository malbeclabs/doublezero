#!/usr/bin/env python3
"""Reduces the shank IDL of the serviceability program to the parts it describes correctly.

shank emits every instruction and every Borsh type of the crate, but only the instructions
with #[account] annotations have account lists, and shank numbers enum variants and errors
by their position in the source. This script:

- keeps the annotated instructions and the types that their args and the IDL accounts reach,
- fills the gaps of an enum with explicit discriminants (`Name = 15`) with `UnusedN`
  placeholder variants, so that a positional decoder reads every value correctly,
- gives each error the code that `impl From<DoubleZeroError> for ProgramError` assigns, and
  drops `Custom`, which has no fixed code,
- replaces the crate version with 0.0.0, so that a release bump does not make the IDL stale.
  The IDL describes the program interface, and the crate version does not name it.

It fails when a kept type references a type that the IDL does not define, or when an enum or
an error cannot be matched with the source. tests/idl_test.rs and the error unit tests check
the result against the program.

Usage: prune_shank_idl.py <shank idl json> <program crate dir> <output json>
"""

import json
import pathlib
import re
import sys


def fail(msg):
    sys.exit(f"prune_shank_idl: {msg}")


def defined_names(node):
    """Yields every `defined` type name that an IDL type node references."""
    if isinstance(node, dict):
        if "defined" in node:
            yield node["defined"]
        for value in node.values():
            yield from defined_names(value)
    elif isinstance(node, list):
        for value in node:
            yield from defined_names(value)


def enum_discriminants(sources, name):
    """Returns the explicit discriminant of each variant of `pub enum name`, or None when the
    enum has no explicit discriminants."""
    pattern = re.compile(r"pub enum " + re.escape(name) + r"\s*\{(.*?)\n\}", re.S)
    bodies = [m.group(1) for src in sources for m in pattern.finditer(src)]
    if len(bodies) != 1:
        fail(f"found {len(bodies)} declarations of enum {name}")
    body = re.sub(r"//[^\n]*", "", bodies[0])
    body = re.sub(r"#\[[^\]]*\]", "", body)
    values = re.findall(r"^\s*(\w+)\s*=\s*(\d+)\s*,?\s*$", body, re.M)
    return [(v, int(n)) for v, n in values] or None


def pad_enum(ty, discriminants):
    variants = ty["type"]["variants"]
    names = [v["name"] for v in variants]
    if names != [v for v, _ in discriminants]:
        fail(f"the variants of {ty['name']} in the IDL do not match the source")
    by_value = {n: v for v, (_, n) in zip(variants, discriminants)}
    if len(by_value) != len(variants):
        fail(f"enum {ty['name']} repeats a discriminant")
    ty["type"]["variants"] = [
        by_value.get(n, {"name": f"Unused{n}"}) for n in range(max(by_value) + 1)
    ]


def error_codes(src):
    impl = re.search(
        r"impl From<DoubleZeroError> for ProgramError \{(.*?)\n\}", src, re.S
    )
    if not impl:
        fail("found no impl From<DoubleZeroError> for ProgramError")
    pairs = re.findall(
        r"DoubleZeroError::(\w+)\s*=>\s*ProgramError::Custom\((\d+)\)", impl.group(1)
    )
    return {name: int(code) for name, code in pairs}


def main():
    raw_path, crate_dir, out_path = sys.argv[1:]
    idl = json.loads(pathlib.Path(raw_path).read_text())
    src_dir = pathlib.Path(crate_dir) / "src"
    sources = [p.read_text() for p in sorted(src_dir.rglob("*.rs"))]

    idl["version"] = "0.0.0"
    idl["instructions"] = [ix for ix in idl["instructions"] if ix["accounts"]]

    types = {t["name"]: t for t in idl["types"]}
    accounts = {a["name"] for a in idl["accounts"]}
    pending = list(defined_names(idl["instructions"])) + list(
        defined_names(idl["accounts"])
    )
    reached = set()
    while pending:
        name = pending.pop()
        if name in reached or name in accounts:
            continue
        if name not in types:
            fail(f"type {name} is referenced but not defined")
        reached.add(name)
        pending.extend(defined_names(types[name]))
    idl["types"] = [t for t in idl["types"] if t["name"] in reached]

    for ty in idl["types"]:
        if ty["type"]["kind"] == "enum":
            discriminants = enum_discriminants(sources, ty["name"])
            if discriminants:
                pad_enum(ty, discriminants)

    codes = error_codes((src_dir / "error.rs").read_text())
    errors = []
    for err in idl["errors"]:
        if err["name"] == "Custom":
            continue
        if err["name"] not in codes:
            fail(f"error {err['name']} has no ProgramError code")
        errors.append({**err, "code": codes[err["name"]]})
    if len({e["code"] for e in errors}) != len(errors):
        fail("two errors have the same code")
    idl["errors"] = sorted(errors, key=lambda e: e["code"])

    pathlib.Path(out_path).write_text(json.dumps(idl, indent=2, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
