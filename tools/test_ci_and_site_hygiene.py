"""Offline regression tests for CI modularization/hardening and docs site a11y."""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS_DIR = ROOT / ".github" / "workflows"
CI_YML = WORKFLOWS_DIR / "ci.yml"
GODOT_SMOKE_SH = ROOT / "scripts" / "ci_godot_smoke.sh"
SITE_DIR = ROOT / "site"


def test_godot_smoke_extracted_from_ci() -> None:
    """ci.yml delegates Godot smoke/capture checks to scripts/ci_godot_smoke.sh."""
    ci_text = CI_YML.read_text(encoding="utf-8")
    ci_lines = ci_text.splitlines()
    assert len(ci_lines) < 450, (
        f"ci.yml regressed to monolithic length: {len(ci_lines)} lines"
    )
    assert "bash scripts/ci_godot_smoke.sh" in ci_text

    smoke_text = GODOT_SMOKE_SH.read_text(encoding="utf-8")
    assert smoke_text.startswith("#!/usr/bin/env bash\n")
    assert "set -euo pipefail" in smoke_text
    assert "\r\n" not in smoke_text, "ci_godot_smoke.sh must use LF line endings"
    for required_marker in (
        "reject_renderer_errors()",
        "run_godot()",
        "expect_explicit_headless_shot_fails()",
        "cmp_committed()",
        "--smoke",
        "--encounter-screen",
        "--newgame-screen",
        "--contracts-screen",
        "--shipyard-screen",
        "--journal-screen",
        "--harbour-screen",
        "--crew-screen",
        "--hunt-screen",
        "--day-report-screen",
        "--contract-strip-screen",
        "--trade-smoke",
        "--market-paid-screen",
        "--first-voyage-hints",
        "--docked-consistency",
        "--departure-check-screen",
        "harbour_seam.tscn",
    ):
        assert required_marker in smoke_text, (
            f"Missing {required_marker!r} in scripts/ci_godot_smoke.sh"
        )


def test_all_workflow_checkouts_disable_persisted_credentials() -> None:
    """Every actions/checkout step in .github/workflows sets persist-credentials."""
    for workflow in sorted(WORKFLOWS_DIR.glob("*.yml")):
        text = workflow.read_text(encoding="utf-8")
        lines = text.splitlines()
        for idx, line in enumerate(lines):
            if "uses: actions/checkout@" in line:
                window = "\n".join(lines[idx : idx + 8])
                assert "persist-credentials: false" in window, (
                    f"{workflow.name}:{idx + 1} omits persist-credentials: false"
                )


def test_godot_downloads_verify_sha256_in_ci() -> None:
    """Linux and Windows Godot downloads in ci.yml verify SHA-256 digests."""
    ci_text = CI_YML.read_text(encoding="utf-8")
    assert "sha256sum -c -" in ci_text
    assert "Get-FileHash -Algorithm SHA256" in ci_text
    assert "$actualGodotSha -ne $godotSha256" in ci_text
    assert "$actualTplSha -ne $tplSha256" in ci_text


def test_site_scrollable_regions_are_keyboard_focusable() -> None:
    """Landing code cards and Starlight pre/table blocks expose tabindex='0'."""
    card_grid = (
        SITE_DIR / "src" / "components" / "CodeCardGrid.astro"
    ).read_text(encoding="utf-8")
    assert 'min-w-0' in card_grid
    assert re.search(r"<pre\b[^>]*tabindex=\"0\"", card_grid), (
        "CodeCardGrid.astro <pre> must set tabindex=\"0\" for keyboard scrolling"
    )

    index_astro = (SITE_DIR / "src" / "pages" / "index.astro").read_text(
        encoding="utf-8"
    )
    assert "../components/CodeCardGrid.astro" in index_astro

    astro_config = (SITE_DIR / "astro.config.mjs").read_text(encoding="utf-8")
    assert "alt: ''" in astro_config
    assert ".sl-markdown-content pre, .sl-markdown-content table" in astro_config
    assert "setAttribute('tabindex','0')" in astro_config

    custom_css = (
        SITE_DIR / "src" / "styles" / "starlight-custom.css"
    ).read_text(encoding="utf-8")
    assert ":root[data-theme='light']" in custom_css
    assert "pre[tabindex='0']:focus-visible" in custom_css
    assert "table[tabindex='0']:focus-visible" in custom_css
