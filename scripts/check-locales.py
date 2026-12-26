#!/usr/bin/env python3
"""Check all shipped TV UI catalogs against English. No third-party dependencies."""

import json
from pathlib import Path
import re
import sys


LOCALES = Path(__file__).resolve().parents[1] / "crates/tv-ui/locales"
TOKEN = re.compile(r"\{[^{}]+\}")


def unique(pairs):
    data = {}
    for key, value in pairs:
        if key in data:
            raise ValueError(f"duplicate key {key!r}")
        data[key] = value
    return data


def load(path):
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    if not isinstance(data, dict):
        raise ValueError("expected an object")
    for key in ("code", "locale", "name"):
        value = data.get(key)
        if not isinstance(value, str) or not value.strip():
            raise ValueError(f"invalid {key}")
        if key != "name" and not re.fullmatch(r"[a-zA-Z0-9_-]+", value):
            raise ValueError(f"invalid {key}")
    if data["code"] != path.stem:
        raise ValueError("code must match the filename")
    strings = data.get("strings")
    if not isinstance(strings, dict) or not strings:
        raise ValueError("missing or empty strings object")
    for key, value in strings.items():
        if not isinstance(value, str) or not value.strip():
            raise ValueError(f"invalid translation for {key}")
    return strings


def issues(strings, english):
    for key in sorted(english.keys() - strings.keys()):
        yield f"missing {key}"
    for key in sorted(strings.keys() - english.keys()):
        yield f"unknown {key}"
    for key in sorted(strings.keys() & english.keys()):
        if sorted(TOKEN.findall(strings[key])) != sorted(TOKEN.findall(english[key])):
            yield f"placeholder mismatch for {key}"


def main():
    try:
        english = load(LOCALES / "en.json")
    except (OSError, ValueError) as error:
        print(f"en.json: {error}", file=sys.stderr)
        return 1
    errors = 0
    files = sorted(LOCALES.glob("*.json"))
    for path in files:
        try:
            problems = list(issues(load(path), english))
        except (OSError, ValueError) as error:
            problems = [error]
        for problem in problems:
            print(f"{path.name}: {problem}", file=sys.stderr)
            errors += 1
    if errors:
        return 1
    print(f"{len(files)} catalogs, {len(english)} translation IDs each")
    return 0


if __name__ == "__main__":
    sys.exit(main())
