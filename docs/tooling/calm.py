#!/usr/bin/env python3
"""The architecture model in docs/calm, and the pages made from it. Standard library only.

    calm.py check            the model, use cases, decisions and architecture.md agree, and the pages are up to date
    calm.py check --model    the same, without the pages (before they are made)
    calm.py place <work>     put the pages that calm docify made in <work> into docs/ (calm.sh generate does this)

Checks:
  model       every node, relationship and flow is complete; every reference exists; every node is used
  use cases   every UC-n names tests as - `file`: "text", and that file has that text
  references  every UC-n and ADR-n named in the model, in use-cases.md or in decisions.md exists
  overview    architecture.md lists every flow and control of the model, and no others
  pages       docs/calm/pages.sha256 matches the model and the templates
"""
import hashlib
import json
import re
import shutil
import sys
from pathlib import Path

DOCS = Path(__file__).resolve().parent.parent
ROOT = DOCS.parent
MODEL = DOCS / "calm" / "dsmr2mqtt.architecture.json"
STAMP = DOCS / "calm" / "pages.sha256"
TEMPLATES = DOCS / "tooling" / "templates"
# What calm docify makes, and where it ends up in docs/
PAGES = {"index.md": "site/docs/index.md", "_diagrams": "site/docs/_diagrams", "nodes": "site/docs/nodes",
         "relationships": "site/docs/relationships", "flows": "site/docs/flows", "uml": "uml"}
KINDS = ("interacts", "connects", "deployed-in", "composed-of", "options")
PROTOCOLS = ("HTTP", "HTTPS", "FTP", "SFTP", "JDBC", "WebSocket", "SocketIO", "LDAP", "AMQP", "TLS", "mTLS", "TCP")


def sources_digest():
    """What the pages are made from: the model, the controls, the URL mapping and the templates."""
    digest = hashlib.sha256()
    for path in sorted([*(DOCS / "calm").rglob("*.json"), *TEMPLATES.rglob("*.md")]):
        digest.update(path.relative_to(DOCS).as_posix().encode() + b"\0" + path.read_bytes() + b"\0")
    return digest.hexdigest()


class Problems(list):
    def add(self, where, what):
        self.append(f"{where}: {what}")


def ends(relationship):
    """The nodes a relationship names, with the interfaces it names on them."""
    kind, value = next((k, v) for k, v in relationship["relationship-type"].items() if k in KINDS)
    if kind == "connects":
        return [(value[side]["node"], value[side].get("interfaces", [])) for side in ("source", "destination")]
    first = value["actor"] if kind == "interacts" else value["container"]
    return [(node, []) for node in [first, *value["nodes"]]]


def check_model(model, problems):
    nodes = {}
    for node in model["nodes"]:
        where = f"node {node.get('unique-id', '?')}"
        for key in ("unique-id", "node-type", "name", "description"):
            if not node.get(key):
                problems.add(where, f"no {key}")
        if node.get("unique-id") in nodes:
            problems.add(where, "named twice")
        nodes[node.get("unique-id")] = {i["unique-id"] for i in node.get("interfaces", [])}

    relationships, used = {}, set()
    for rel in model["relationships"]:
        where = f"relationship {rel.get('unique-id', '?')}"
        if rel.get("unique-id") in relationships:
            problems.add(where, "named twice")
        relationships[rel.get("unique-id")] = rel
        if not rel.get("description"):
            problems.add(where, "no description")
        if len([k for k in rel.get("relationship-type", {}) if k in KINDS]) != 1:
            problems.add(where, f"needs exactly one of {', '.join(KINDS)}")
            continue
        if rel.get("protocol", "TCP") not in PROTOCOLS:
            problems.add(where, f"CALM 1.0 has no protocol {rel['protocol']}")
        for node, interfaces in ends(rel):
            used.add(node)
            if node not in nodes:
                problems.add(where, f"no node {node}")
            for interface in interfaces:
                if interface not in nodes.get(node, ()):
                    problems.add(where, f"{node} has no interface {interface}")
    for node in nodes:
        if node not in used:
            problems.add(f"node {node}", "no relationship uses it")

    for flow in model["flows"]:
        where = f"flow {flow.get('unique-id', '?')}"
        steps = flow.get("transitions", [])
        if not steps:
            problems.add(where, "no steps")
        if [s.get("sequence-number") for s in steps] != list(range(1, len(steps) + 1)):
            problems.add(where, "steps are not numbered 1, 2, 3 ...")
        for step in steps:
            if step.get("relationship-unique-id") not in relationships:
                problems.add(where, f"no relationship {step.get('relationship-unique-id')}")
            if step.get("direction", "source-to-destination") not in ("source-to-destination", "destination-to-source"):
                problems.add(where, f"unknown direction {step['direction']}")

    mapping = json.loads((DOCS / "calm" / "url-mapping.json").read_text())
    for url, file in mapping.items():
        if not (DOCS / "calm" / file).is_file():
            problems.add("url-mapping.json", f"{file} does not exist")
    for name, control in model.get("controls", {}).items():
        for requirement in control.get("requirements", []):
            if requirement.get("requirement-url") not in mapping:
                problems.add(f"control {name}", "its requirement-url is not in url-mapping.json")


def sections(path, prefix):
    """{"UC-1": text of that section, ...} of a page with "## UC-1: ..." headings."""
    text = path.read_text()
    parts = re.split(rf"^## ({prefix}-\d+):", text, flags=re.M)
    return dict(zip(parts[1::2], parts[2::2]))


def check_documents(model, problems):
    use_cases = sections(DOCS / "use-cases.md", "UC")
    decisions = sections(DOCS / "decisions.md", "ADR")
    if not use_cases:
        problems.add("use-cases.md", "no use cases")

    for name, text in use_cases.items():
        tests = re.findall(r'^- `([^`]+)`: "(.+)"$', text, flags=re.M)
        if not tests:
            problems.add(f"use-cases.md {name}", "names no test")
        for file, quote in tests:
            path = ROOT / file
            if not path.is_file():
                problems.add(f"use-cases.md {name}", f"{file} does not exist")
            elif quote not in path.read_text(errors="replace"):
                problems.add(f"use-cases.md {name}", f"{file} does not have {quote!r}")

    named = {
        "the model": json.dumps(model),
        "use-cases.md": (DOCS / "use-cases.md").read_text(),
        "decisions.md": (DOCS / "decisions.md").read_text(),
    }
    for where, text in named.items():
        for ref in sorted(set(re.findall(r"(?<![\w-])(UC|ADR)-(\d+)", text))):
            name = "-".join(ref)
            if name not in (use_cases if ref[0] == "UC" else decisions):
                problems.add(where, f"names {name}, which does not exist")

    overview = (DOCS / "architecture.md").read_text()
    listed = set(re.findall(r"\]\(flows/([a-z0-9-]+)\.md\)", overview))
    flows = {f["unique-id"] for f in model["flows"]}
    for flow in sorted(flows - listed):
        problems.add("architecture.md", f"does not list flow {flow}")
    for flow in sorted(listed - flows):
        problems.add("architecture.md", f"lists flow {flow}, which is not in the model")
    for control in model.get("controls", {}):
        if f"`{control}`" not in overview:
            problems.add("architecture.md", f"does not list control {control}")


def check(with_pages):
    model = json.loads(MODEL.read_text())
    problems = Problems()
    check_model(model, problems)
    check_documents(model, problems)
    if with_pages and (not STAMP.is_file() or STAMP.read_text().strip() != sources_digest()):
        problems.add("docs/", "the pages are older than the model: run task calm:docs")
    for problem in problems:
        print(f"failed  {problem}", file=sys.stderr)
    if problems:
        return 1
    print(f"ok      CALM model: {len(model['nodes'])} nodes, {len(model['relationships'])} relationships, "
          f"{len(model['flows'])} flows; {len(sections(DOCS / 'use-cases.md', 'UC'))} use cases with tests")
    return 0


def tidy_page(path):
    """Paths in the front matter relative to the page; no trailing spaces or runs of empty lines."""
    text = path.read_text()
    up = "../" * (len(path.relative_to(DOCS).parts) - 1)
    text = re.sub(r"^architecture: .*$", f"architecture: {up}calm/{MODEL.name}", text, count=1, flags=re.M)
    text = re.sub(r"^url-to-local-file-mapping: .*$", f"url-to-local-file-mapping: {up}calm/url-mapping.json", text,
                  count=1, flags=re.M)
    text = re.sub(r"[ \t]+\n", "\n", text)
    text = re.sub(r"\n{3,}", "\n\n", text).strip("\n") + "\n"
    path.write_text(text)


def tidy_diagram(path):
    """calm docify gives every diagram a random id: use one made from the file name, so the same model gives the same files."""
    text = path.read_text()
    ids = set(re.findall(r'\bid="(diagram-[0-9a-z]+|mermaid-[0-9]+)"', text))
    for n, old in enumerate(sorted(ids)):
        new = f"{path.stem}-{n}"
        text = re.sub(rf"{re.escape(old)}(?![0-9a-z])", new, text)
    path.write_text(text)


def place(work):
    pages = diagrams = 0
    for target, source in PAGES.items():
        target, source = DOCS / target, work / source
        if target.is_dir():
            shutil.rmtree(target)
        elif target.exists():
            target.unlink()
        if not source.exists():
            continue
        if source.is_dir():
            shutil.copytree(source, target)
        else:
            shutil.copyfile(source, target)
        for path in [target] if target.is_file() else sorted(target.rglob("*")):
            if path.suffix == ".md":
                tidy_page(path)
                pages += 1
            elif path.suffix == ".svg":
                tidy_diagram(path)
                diagrams += 1
    STAMP.write_text(sources_digest() + "\n")
    print(f"ok      {pages} pages, {diagrams} diagrams")
    return 0


def main(args):
    if args in (["check"], ["check", "--model"]):
        return check(with_pages="--model" not in args)
    if len(args) == 2 and args[0] == "place":
        return place(Path(args[1]).resolve())
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
