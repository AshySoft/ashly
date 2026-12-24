import datetime
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CHANGELOG = ROOT / "CHANGELOG.md"
MANIFEST = ROOT / "Cargo.toml"
LOCK = ROOT / "Cargo.lock"
PACKAGE = ROOT / "editors/emacs/ashly.el"
RELEASE = re.compile(r"chore\(release\): (\d+\.\d+\.\d+)")
COMMIT = re.compile(r"(feat|fix|perf)(?:\(([^)]+)\))?(!)?: (.+)")
TOPICS = {
    "Language": [
        "analyzer", "budgets", "calls", "capabilities", "cleanup", "collector", "compiled", "compiler", "constants",
        "control", "core", "declarations", "embedding", "errors", "forms", "interpreter", "liveness", "loading",
        "loops", "macros", "modules", "patterns", "prelude", "printer", "reader", "stamps", "values", "vm",
    ],
    "Core library": [
        "bits", "builtins", "collections", "functions", "generators", "lists", "methods", "numbers", "predicates",
        "print", "put", "records", "sequences", "series", "sets", "sort", "streams", "strings", "symbols", "tables", "types",
        "vectors", "walk", "walks",
    ],
    "Standard library": [
        "base64", "bytes", "compression", "csv", "decimal", "file", "files", "gzip", "hash", "hex", "http", "json", "math",
        "net", "os", "process", "property", "random", "regex", "stats", "time", "tls", "toml", "url", "websocket",
        "yaml",
    ],
    "Tools": [
        "build", "debugger", "fmt", "inspector", "lint", "profiler", "repl", "runner", "server", "site", "stickers",
        "testing", "tracing",
    ],
    "Editors": ["emacs"],
}
TOPIC = {scope: topic for topic, scopes in TOPICS.items() for scope in scopes}
KINDS = {"feat": "Features", "perf": "Performance", "fix": "Bug fixes"}


def git(*words):
    return subprocess.run(["git", *words], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()


def refuse(message):
    sys.exit(f"release: {message}")


def current():
    return re.search(r'^version = "(\d+)\.(\d+)\.(\d+)"$', MANIFEST.read_text(), re.M).groups()


def last_tag():
    tags = git("tag", "--merged", "HEAD", "--list", "v*", "--sort=-v:refname").splitlines()
    if not tags:
        refuse("no release tag precedes HEAD, so the first release is written by hand")
    return tags[0]


def changes(tag):
    found = []
    for subject in git("log", "--first-parent", "--reverse", "--format=%s", f"{tag}..HEAD").splitlines():
        matched = COMMIT.fullmatch(subject)
        if not matched:
            continue
        kind, scope, breaking, text = matched.groups()
        if kind == "fix" and scope == "tests":
            continue
        if scope not in TOPIC:
            refuse(f"the scope of this commit names no topic: {subject}")
        found.append((kind, TOPIC[scope], bool(breaking), text))
    return found


def next_version(found):
    major, minor, patch = map(int, current())
    breaking = any(change[2] for change in found)
    featured = any(change[0] == "feat" for change in found)
    if major == 0:
        return f"0.{minor + 1}.0" if breaking else f"0.{minor}.{patch + 1}"
    if breaking:
        return f"{major + 1}.0.0"
    return f"{major}.{minor + 1}.0" if featured else f"{major}.{minor}.{patch + 1}"


def unreleased(text):
    matched = re.search(r"^## Unreleased\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not matched:
        refuse("CHANGELOG.md has no Unreleased section")
    return matched


def section(version, highlights, found):
    lines = [f"## {version} - {datetime.date.today().isoformat()}", ""]
    if highlights:
        lines += ["### Highlights", "", highlights, ""]
    upgrades = [change for change in found if change[2]]
    if upgrades:
        lines += ["### Upgrade notes", ""] + [f"- {text}" for _, _, _, text in upgrades] + [""]
    for topic in TOPICS:
        mine = [change for change in found if change[1] == topic]
        if not mine:
            continue
        lines += [f"### {topic}", ""]
        for kind, heading in KINDS.items():
            items = [text for made, _, _, text in mine if made == kind]
            if items:
                lines += [f"#### {heading}", ""] + [f"- {text}" for text in items] + [""]
    return "\n".join(lines).rstrip() + "\n"


def prepare(write):
    head = git("log", "-1", "--format=%s")
    if RELEASE.fullmatch(head):
        refuse(f"the head is already a release commit: {head}")
    found = changes(last_tag())
    if not found:
        refuse("no feat, fix or perf commit since the last release")
    version = next_version(found)
    text = CHANGELOG.read_text()
    matched = unreleased(text)
    made = section(version, matched[1].strip(), found)
    changelog = text[: matched.start()] + "## Unreleased\n\n" + made + ("\n" + text[matched.end() :] if text[matched.end() :] else "")
    if not write:
        print(made)
        return
    CHANGELOG.write_text(changelog)
    MANIFEST.write_text(re.sub(r'^version = "[^"]+"$', f'version = "{version}"', MANIFEST.read_text(), count=1, flags=re.M))
    lock, count = re.subn(r'(\[\[package\]\]\nname = "ashly"\nversion = )"[^"]+"', rf'\1"{version}"', LOCK.read_text())
    if count != 1:
        refuse("Cargo.lock holds no single entry for ashly")
    LOCK.write_text(lock)
    package, count = re.subn(r"^;; Version: .+$", f";; Version: {version}", PACKAGE.read_text(), count=1, flags=re.M)
    if count != 1:
        refuse("the Emacs package has no Version header")
    PACKAGE.write_text(package)
    print(version)


def notes(version):
    matched = re.search(rf"^## {re.escape(version)} - [^\n]*\n(.*?)(?=^## |\Z)", CHANGELOG.read_text(), re.M | re.S)
    if not matched:
        refuse(f"CHANGELOG.md has no section for {version}")
    print(matched[1].strip())


def main():
    match sys.argv[1:]:
        case ["prepare"]:
            prepare(True)
        case ["preview"]:
            prepare(False)
        case ["notes", version]:
            notes(version)
        case _:
            refuse("usage: release.py prepare | preview | notes VERSION")


main()
