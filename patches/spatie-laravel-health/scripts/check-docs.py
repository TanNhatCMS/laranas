#!/usr/bin/env python3
"""Validate guide metadata, fenced examples and local Markdown links."""
from pathlib import Path
import re

root = Path(__file__).resolve().parent.parent
pages = sorted((root / "docs").rglob("*.md"))
for page in pages + [root / "README.md"]:
    text = page.read_text(encoding="utf-8")
    if page in pages:
        if page == root / "docs/_index.md":
            assert re.match(r"---\ntitle: v1\nslogan: .+\ngithubUrl: https://github.com/spatie/laravel-health-rust\nbranch: main\n---\n", text), page
        else:
            assert re.match(r"---\ntitle: .+\n(?:weight: \d+\n)?---\n", text), page
    assert len(re.findall(r"^```", text, re.M)) % 2 == 0, page
    assert not re.search(r"^```(?:php|rust,)", text, re.M), page
    for example in re.findall(r"^```rust\n(.*?)^```", text, re.M | re.S):
        assert not re.search(r"^(?:#(?: |$)|fn )", example, re.M), page
    for link, fragment in re.findall(r"\]\(([^)#]+)(?:#([^)]*))?\)", text):
        if ":" not in link and not link.startswith("#"):
            target = page.parent / link
            assert target.exists(), (page, link)
            if page in pages:
                assert target.resolve().is_relative_to(root / "docs"), (page, "Use a GitHub URL for repository files", link)
            if fragment:
                assert f'id="{fragment}"' in target.read_text(encoding="utf-8"), (page, link, fragment)
print(f"Validated {len(pages)} guide pages, fences and local links")
