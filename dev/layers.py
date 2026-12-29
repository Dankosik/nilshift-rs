import json
import subprocess
from pathlib import Path

graph = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1", "--all-features"
]))
root = Path(graph["workspace_root"])
bricks = root / "platform/bricks"
assembly = root / "platform/assembly"
local = {
    package["id"]: Path(package["manifest_path"]).parent
    for package in graph["packages"]
    if package["source"] is None
}
dependencies = {node["id"]: node["dependencies"] for node in graph["resolve"]["nodes"]}

for package, path in local.items():
    if path.is_relative_to(bricks):
        allowed = (bricks,)
    elif path.is_relative_to(assembly) or path.is_relative_to(root / "examples"):
        allowed = (bricks, assembly)
    else:
        continue

    pending = set(dependencies[package])
    seen = {package}
    while pending:
        dep = pending.pop()
        if dep in local and not any(local[dep].is_relative_to(layer) for layer in allowed):
            raise SystemExit(f"{path.relative_to(root)} depends on forbidden package {local[dep]}")
        seen.add(dep)
        pending.update(set(dependencies[dep]) - seen)
    print(f"PASS {path.relative_to(root)} ({len(seen) - 1} dependencies)")
