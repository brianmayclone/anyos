"""Check the patched Mesa 25.0.7 Zink allocation policy in an unpacked source tree.

Usage: python3 tests/graphics/zink_allocation.py path/to/mesa-25.0.7
This checks source decisions independently of any Vulkan device.
"""
import ast
import itertools
from pathlib import Path
import re
import sys

def require(condition, reason):
    if not condition:
        raise ValueError(reason)

def function(source, name):
    text = re.sub(r"/\*.*?\*/|//[^\n]*", " ", source, flags=re.S)
    match = re.search(r"^" + name + r"\s*\([^;{}]*\)\s*\{.*?^\}", text, re.M | re.S)
    require(match, f"function {name} not found")
    return match[0]

def decision(expr, values):
    # These two C conditions have only boolean operators and a flag mask.
    # Interpret just those nodes, without executing any text from an input file.
    text = expr.replace("ded.", "").replace("&&", " and ").replace("||", " or ").replace("!", " not ")
    def visit(node):
        if isinstance(node, ast.Name) and node.id in values:
            return values[node.id]
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.Not):
            return not visit(node.operand)
        if isinstance(node, ast.BoolOp):
            return (all if isinstance(node.op, ast.And) else any)([visit(v) for v in node.values])
        if isinstance(node, ast.BinOp) and isinstance(node.op, ast.BitAnd):
            return visit(node.left) & visit(node.right)
        raise ValueError(f"unrecognised expression: {expr}")
    return bool(visit(ast.parse(" ".join(text.split()), mode="eval").body))

def cache(body):
    matches = list(re.finditer(r"\binit_pb_cache\s*=\s*([^;]+);", body))
    require(len(matches) == 1, "expected one decision to initialise the cache entry")
    init = matches[0]
    for extra in ("ai", "prio"):
        change = re.search(r"(?<![.\w])pNext\s*=\s*&" + extra + r"\s*;", body)
        require(change and init.start() < change.start(), f"cache decision must precede {extra}")
    require(re.search(r"if\s*\(\s*init_pb_cache\s*\)\s*\{[^}]*use_reusable_pool\s*=\s*true\s*;[^}]*pb_cache_init_entry\(", body),
            "cache decision no longer gates reusable entries")
    for pnext, flags in itertools.product((False, True), range(4)):
        found = decision(init[1], dict(pNext=pnext, flags=flags, ZINK_ALLOC_NO_SUBALLOC=2))
        require(found == (not pnext and flags in (0, 1)), f"cache: pNext={pnext}, flags={flags}, mask=2")

def dedicated(body):
    require(re.search(r"\bbool\s+external\b", body.partition("{")[0]), "external argument missing")
    matches = re.findall(r"\bneed_dedicated\s*\|=\s*([^;]+);", body)
    require(len(matches) == 1, "expected dedicated requirements accumulated across planes")
    require("bufferImageGranularity > 1" in body and "req2.memoryRequirements.size <= (1u << 20)" in body,
            "small images can share a slab with buffers")
    for required, external, mixed, preferred in itertools.product((False, True), repeat=4):
        found = decision(matches[0], dict(external=external, mixed=mixed, requiresDedicatedAllocation=required,
                                           prefersDedicatedAllocation=preferred))
        expected = required or ((external or mixed) and preferred)
        require(found == expected, f"dedicated: requires={required}, external={external}, prefers={preferred}")

def reject(check, text):
    try:
        check(text)
    except ValueError:
        return
    raise AssertionError(f"negative control passed: {check.__name__}")

if len(sys.argv) != 2:
    sys.exit(__doc__)
folder = Path(sys.argv[1]) / "src/gallium/drivers/zink"
bo = function((folder / "zink_bo.c").read_text(), "bo_create_internal")
image = function((folder / "zink_resource.c").read_text(), "get_image_memory_requirement")
allocation = function((folder / "zink_bo.c").read_text(), "zink_bo_create")
require("if (!pNext && !(flags & (ZINK_ALLOC_NO_SUBALLOC | ZINK_ALLOC_SPARSE))" in allocation,
        "an external allocation could use a slab")
require("use_reusable_pool = !pNext && !(flags & ZINK_ALLOC_NO_SUBALLOC)" in allocation,
        "cache lookup must also exclude caller chains")
require(all(flag in (folder / "zink_resource.c").read_text().split("const bool external =")[-1].split(";")[0]
            for flag in ("alloc_info->external", "alloc_info->shared", "alloc_info->whandle",
                         "alloc_info->user_mem", "PIPE_BIND_SHARED", "VK_IMAGE_CREATE_DISJOINT_BIT", "ZINK_BIND_VIDEO", "ZINK_BIND_DMABUF")),
        "external images must retain their allocation preference")
bad = []
for check, body in [(cache, bo), (dedicated, image)]:
    try:
        check(body)
        print(f"{check.__name__}: {8 if check is cache else 16} cases OK")
    except ValueError as err:
        bad.append(str(err))
if bad:
    sys.exit("FAILED: " + " / ".join(bad))

# Move the decision past an injected pNext extension; separately restore
# the prior preference-only policy and drop the no-suballocation guard.
reject(cache, bo.replace("{", "{ pNext = &ai;", 1))
reject(cache, re.sub(r"\binit_pb_cache\s*=[^;]+;", "init_pb_cache = !pNext;", bo))
reject(dedicated, re.sub(r"\bneed_dedicated\s*\|=[^;]+;",
                         "need_dedicated |= ded.requiresDedicatedAllocation || ded.prefersDedicatedAllocation;", image))
print("three negative controls rejected")
