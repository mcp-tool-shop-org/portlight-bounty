#!/usr/bin/env bash
# Headless smoke checks, Xvfb + OpenGL captures, and committed screenshot
# comparisons for the Godot chart. Run by CI's godot job and runnable locally
# on Linux with Godot 4.7.2 and xvfb-run installed.
set -euo pipefail
cd "$(dirname "$0")/.."

reject_renderer_errors() {
  local log="$1"
  if grep -nE 'Parameter "t" is null|viewport image was empty|servers/rendering/' "$log"; then
    echo "Godot log ${log} contains a renderer error or an empty viewport image."
    exit 1
  fi
}
run_godot() {
  local log="$1"
  shift
  set +e
  "$@" >"$log" 2>&1
  local code=$?
  cat "$log"
  set -e
  reject_renderer_errors "$log"
  if [ "$code" -ne 0 ]; then
    echo "Godot exited ${code}"
    exit "$code"
  fi
}
run_godot /tmp/godot-import.log \
  godot --headless --path godot --import --quit
run_godot /tmp/godot-headless-smoke.log \
  godot --headless --path godot -- --smoke
# An explicit shot on headless cannot be drawn. Main exits 1 and
# writes no file. The plain smoke above stays exit 0. This log
# contains the dummy-renderer error, so it is not run_godot.
expect_explicit_headless_shot_fails() {
  local log="$1"
  shift
  set +e
  "$@" >"$log" 2>&1
  local code=$?
  set -e
  cat "$log"
  if [ "$code" -ne 1 ]; then
    echo "explicit headless capture exited ${code}, expected 1"
    exit 1
  fi
  if grep -q 'portlight smoke ok' "$log" || grep -q 'portlight encounter smoke ok' "$log" || grep -q 'portlight newgame smoke ok' "$log" || grep -q 'portlight contracts smoke ok' "$log" || grep -q 'portlight shipyard smoke ok' "$log" || grep -q 'portlight journal smoke ok' "$log" || grep -q 'portlight harbour smoke ok' "$log" || grep -q 'portlight crew smoke ok' "$log" || grep -q 'portlight hunt smoke ok' "$log" || grep -q 'portlight day-report smoke ok' "$log" || grep -q 'portlight trade smoke ok' "$log" || grep -q 'portlight first-voyage-hints smoke ok' "$log" || grep -q 'portlight docked-consistency smoke ok' "$log"; then
    echo "explicit headless capture printed smoke ok"
    exit 1
  fi
  if ! grep -q 'FAILED' "$log"; then
    echo "explicit headless capture did not print FAILED"
    exit 1
  fi
}
rm -f /tmp/hs.png
expect_explicit_headless_shot_fails /tmp/godot-headless-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs.png \
  godot --headless --path godot -- --smoke
if [ -f /tmp/hs.png ]; then
  echo "headless PORTLIGHT_SHOT wrote /tmp/hs.png"
  exit 1
fi
rm -f /tmp/hs-encounter.png
expect_explicit_headless_shot_fails /tmp/godot-headless-encounter-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-encounter.png \
  godot --headless --path godot -- --encounter-screen
if [ -f /tmp/hs-encounter.png ]; then
  echo "headless encounter PORTLIGHT_SHOT wrote a file"
  exit 1
fi
rm -f /tmp/hs-galleon.png
expect_explicit_headless_shot_fails /tmp/godot-headless-galleon-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-galleon.png \
  godot --headless --path godot -- --encounter-galleon
if [ -f /tmp/hs-galleon.png ]; then
  echo "headless galleon PORTLIGHT_SHOT wrote a file"
  exit 1
fi
# --art-docs and PORTLIGHT_ART_DOCS request a capture. Headless
# must fail them. Only the implicit /tmp default is skipped.
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-galleon.log \
  godot --headless --path godot -- --art-docs --encounter-galleon
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-env.log \
  env PORTLIGHT_ART_DOCS=1 \
  godot --headless --path godot -- --encounter-galleon
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-screen.log \
  godot --headless --path godot -- --art-docs --encounter-screen
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-art.log \
  godot --headless --path godot -- --art-docs --art
run_godot /tmp/godot-encounter-smoke.log \
  godot --headless --path godot -- --encounter-screen
if ! grep -q 'portlight encounter smoke ok' /tmp/godot-encounter-smoke.log; then
  echo "encounter smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-newgame.png
expect_explicit_headless_shot_fails /tmp/godot-headless-newgame-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-newgame.png \
  godot --headless --path godot -- --newgame-screen
if [ -f /tmp/hs-newgame.png ]; then
  echo "headless newgame PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-newgame.log \
  godot --headless --path godot -- --art-docs --newgame-screen
run_godot /tmp/godot-newgame-smoke.log \
  godot --headless --path godot -- --newgame-screen
if ! grep -q 'portlight newgame smoke ok' /tmp/godot-newgame-smoke.log; then
  echo "newgame smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-contracts.png
expect_explicit_headless_shot_fails /tmp/godot-headless-contracts-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-contracts.png \
  godot --headless --path godot -- --contracts-screen
if [ -f /tmp/hs-contracts.png ]; then
  echo "headless contracts PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-contracts.log \
  godot --headless --path godot -- --art-docs --contracts-screen
run_godot /tmp/godot-contracts-smoke.log \
  godot --headless --path godot -- --contracts-screen
if ! grep -q 'portlight contracts smoke ok' /tmp/godot-contracts-smoke.log; then
  echo "contracts smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-shipyard.png
expect_explicit_headless_shot_fails /tmp/godot-headless-shipyard-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-shipyard.png \
  godot --headless --path godot -- --shipyard-screen
if [ -f /tmp/hs-shipyard.png ]; then
  echo "headless shipyard PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-shipyard.log \
  godot --headless --path godot -- --art-docs --shipyard-screen
run_godot /tmp/godot-shipyard-smoke.log \
  godot --headless --path godot -- --shipyard-screen
if ! grep -q 'portlight shipyard smoke ok' /tmp/godot-shipyard-smoke.log; then
  echo "shipyard smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-journal.png
expect_explicit_headless_shot_fails /tmp/godot-headless-journal-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-journal.png \
  godot --headless --path godot -- --journal-screen
if [ -f /tmp/hs-journal.png ]; then
  echo "headless journal PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-journal.log \
  godot --headless --path godot -- --art-docs --journal-screen
run_godot /tmp/godot-journal-smoke.log \
  godot --headless --path godot -- --journal-screen
if ! grep -q 'portlight journal smoke ok' /tmp/godot-journal-smoke.log; then
  echo "journal smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-harbour.png
expect_explicit_headless_shot_fails /tmp/godot-headless-harbour-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-harbour.png \
  godot --headless --path godot -- --harbour-screen
if [ -f /tmp/hs-harbour.png ]; then
  echo "headless harbour PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-harbour.log \
  godot --headless --path godot -- --art-docs --harbour-screen
run_godot /tmp/godot-harbour-smoke.log \
  godot --headless --path godot -- --harbour-screen
if ! grep -q 'portlight harbour smoke ok' /tmp/godot-harbour-smoke.log; then
  echo "harbour smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-crew.png
expect_explicit_headless_shot_fails /tmp/godot-headless-crew-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-crew.png \
  godot --headless --path godot -- --crew-screen
if [ -f /tmp/hs-crew.png ]; then
  echo "headless crew PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-crew.log \
  godot --headless --path godot -- --art-docs --crew-screen
run_godot /tmp/godot-crew-smoke.log \
  godot --headless --path godot -- --crew-screen
if ! grep -q 'portlight crew smoke ok' /tmp/godot-crew-smoke.log; then
  echo "crew smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-hunt.png
expect_explicit_headless_shot_fails /tmp/godot-headless-hunt-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-hunt.png \
  godot --headless --path godot -- --hunt-screen
if [ -f /tmp/hs-hunt.png ]; then
  echo "headless hunt PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-hunt.log \
  godot --headless --path godot -- --art-docs --hunt-screen
run_godot /tmp/godot-hunt-smoke.log \
  godot --headless --path godot -- --hunt-screen
if ! grep -q 'portlight hunt smoke ok' /tmp/godot-hunt-smoke.log; then
  echo "hunt smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-loss-outcome.png
expect_explicit_headless_shot_fails /tmp/godot-headless-loss-outcome-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-loss-outcome.png \
  godot --headless --path godot -- --encounter-loss-outcome
if [ -f /tmp/hs-loss-outcome.png ]; then
  echo "headless loss-outcome PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-loss-outcome.log \
  godot --headless --path godot -- --art-docs --encounter-loss-outcome
run_godot /tmp/godot-encounter-sunk-smoke.log \
  godot --headless --path godot -- --encounter-sunk
if ! grep -q 'portlight encounter-sunk smoke ok' /tmp/godot-encounter-sunk-smoke.log; then
  echo "encounter-sunk smoke did not report ok"
  exit 1
fi
run_godot /tmp/godot-storm-sunk-smoke.log \
  godot --headless --path godot -- --storm-sunk
if ! grep -q 'portlight storm-sunk smoke ok' /tmp/godot-storm-sunk-smoke.log; then
  echo "storm-sunk smoke did not report ok"
  exit 1
fi
run_godot /tmp/godot-loss-outcome-smoke.log \
  godot --headless --path godot -- --encounter-loss-outcome
if ! grep -q 'portlight loss-outcome smoke ok' /tmp/godot-loss-outcome-smoke.log; then
  echo "loss-outcome smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-day-report.png
expect_explicit_headless_shot_fails /tmp/godot-headless-day-report-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-day-report.png \
  godot --headless --path godot -- --day-report-screen
if [ -f /tmp/hs-day-report.png ]; then
  echo "headless day-report PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-day-report.log \
  godot --headless --path godot -- --art-docs --day-report-screen
run_godot /tmp/godot-day-report-smoke.log \
  godot --headless --path godot -- --day-report-screen
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-smoke.log; then
  echo "day-report smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-day-report-week.png
expect_explicit_headless_shot_fails /tmp/godot-headless-day-report-week-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-day-report-week.png \
  godot --headless --path godot -- --day-report-week
if [ -f /tmp/hs-day-report-week.png ]; then
  echo "headless day-report-week PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-day-report-week.log \
  godot --headless --path godot -- --art-docs --day-report-week
run_godot /tmp/godot-day-report-week-smoke.log \
  godot --headless --path godot -- --day-report-week
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-week-smoke.log; then
  echo "day-report-week smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-day-report-arrival.png
expect_explicit_headless_shot_fails /tmp/godot-headless-day-report-arrival-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-day-report-arrival.png \
  godot --headless --path godot -- --day-report-arrival
if [ -f /tmp/hs-day-report-arrival.png ]; then
  echo "headless day-report-arrival PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-day-report-arrival.log \
  godot --headless --path godot -- --art-docs --day-report-arrival
run_godot /tmp/godot-day-report-arrival-smoke.log \
  godot --headless --path godot -- --day-report-arrival
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-arrival-smoke.log; then
  echo "day-report-arrival smoke did not report ok"
  exit 1
fi
# Contract fail: real seed-1 expiry (Session verbs), then the frame.
rm -f /tmp/hs-day-report-expired.png
expect_explicit_headless_shot_fails /tmp/godot-headless-day-report-expired-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-day-report-expired.png \
  godot --headless --path godot -- --day-report-expired
if [ -f /tmp/hs-day-report-expired.png ]; then
  echo "headless day-report-expired PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-day-report-expired.log \
  godot --headless --path godot -- --art-docs --day-report-expired
run_godot /tmp/godot-day-report-expired-smoke.log \
  godot --headless --path godot -- --day-report-expired
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-expired-smoke.log; then
  echo "day-report-expired smoke did not report ok"
  exit 1
fi
rm -f /tmp/hs-contract-strip.png
expect_explicit_headless_shot_fails /tmp/godot-headless-contract-strip-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-contract-strip.png \
  godot --headless --path godot -- --contract-strip-screen
if [ -f /tmp/hs-contract-strip.png ]; then
  echo "headless contract-strip PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-contract-strip.log \
  godot --headless --path godot -- --art-docs --contract-strip-screen
run_godot /tmp/godot-contract-strip-smoke.log \
  godot --headless --path godot -- --contract-strip-screen
if ! grep -q 'portlight contract-strip smoke ok' /tmp/godot-contract-strip-smoke.log; then
  echo "contract-strip smoke did not report ok"
  exit 1
fi
# T-Q / T-N: Qty 10 buy, sail, Qty 10 sell that settles a contract.
run_godot /tmp/godot-trade-smoke.log \
  godot --headless --path godot -- --trade-smoke
if ! grep -q 'portlight trade smoke ok' /tmp/godot-trade-smoke.log; then
  echo "trade smoke did not report ok"
  exit 1
fi
# T-N frames: the same settle, then a staged two-line + more notice.
rm -f /tmp/hs-market-paid.png
expect_explicit_headless_shot_fails /tmp/godot-headless-market-paid-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-market-paid.png \
  godot --headless --path godot -- --market-paid-screen
if [ -f /tmp/hs-market-paid.png ]; then
  echo "headless market-paid PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-market-paid.log \
  godot --headless --path godot -- --art-docs --market-paid-screen
run_godot /tmp/godot-market-paid-smoke.log \
  godot --headless --path godot -- --market-paid-screen
if ! grep -q 'portlight trade smoke ok' /tmp/godot-market-paid-smoke.log; then
  echo "market-paid smoke did not report ok"
  exit 1
fi
# First-voyage hints: Merchant Ada seed 1, real verbs; the
# bridge's state.ui.hint equals the ChartHint label at every step.
rm -f /tmp/hs-chart-hint.png
expect_explicit_headless_shot_fails /tmp/godot-headless-chart-hint-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-chart-hint.png \
  godot --headless --path godot -- --first-voyage-hints
if [ -f /tmp/hs-chart-hint.png ]; then
  echo "headless first-voyage-hints PORTLIGHT_SHOT wrote a file"
  exit 1
fi
run_godot /tmp/godot-first-voyage-hints-smoke.log \
  godot --headless --path godot -- --first-voyage-hints
if ! grep -q 'portlight first-voyage-hints smoke ok' /tmp/godot-first-voyage-hints-smoke.log; then
  echo "first-voyage-hints smoke did not report ok"
  exit 1
fi
# Docked consistency: Escape = Close (confirm first) on every desk,
# Contracts and Crew close on undock, one desk at a time, the
# encounter wins. Real verbs, no frames.
run_godot /tmp/godot-docked-consistency-smoke.log \
  godot --headless --path godot -- --docked-consistency
if ! grep -q 'portlight docked-consistency smoke ok' /tmp/godot-docked-consistency-smoke.log; then
  echo "docked-consistency smoke did not report ok"
  exit 1
fi
# Departure check: F9 crew line, clean sail, late panel, Escape /
# Stay keep port, Sail anyway departs. Real Session verbs only.
rm -f /tmp/hs-departure-check.png
expect_explicit_headless_shot_fails /tmp/godot-headless-departure-check-shot.log \
  env PORTLIGHT_SHOT=/tmp/hs-departure-check.png \
  godot --headless --path godot -- --departure-check-screen
if [ -f /tmp/hs-departure-check.png ]; then
  echo "headless departure-check PORTLIGHT_SHOT wrote a file"
  exit 1
fi
expect_explicit_headless_shot_fails /tmp/godot-headless-art-docs-departure-check.log \
  godot --headless --path godot -- --art-docs --departure-check-screen
run_godot /tmp/godot-departure-check-smoke.log \
  godot --headless --path godot -- --departure-check-screen
if ! grep -q 'portlight departure-check smoke ok' /tmp/godot-departure-check-smoke.log; then
  echo "departure-check smoke did not report ok"
  exit 1
fi
run_godot /tmp/godot-gl-smoke.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SMOKE=1 PORTLIGHT_SHOT=/tmp/portlight-chart-1280.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --smoke
# Filename is not encounter-*.png. The capture mode still has to
# accept the ink ground. A flat rejection exits non-zero.
run_godot /tmp/godot-galleon.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/galleon1.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --encounter-galleon
if ! grep -q 'portlight smoke ok' /tmp/godot-galleon.log; then
  echo "galleon capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/galleon1.png ]; then
  echo "galleon capture did not write /tmp/galleon1.png"
  exit 1
fi
# An explicit directory requests the five frames. The path is /tmp.
# Phase lines are the script, not the filenames.
run_godot /tmp/godot-encounter-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_ENCOUNTER_DIR=/tmp \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --encounter-screen
if ! grep -q 'encounter phase boarding' /tmp/godot-encounter-frames.log; then
  echo "encounter capture did not advance past naval"
  exit 1
fi
if ! grep -q 'portlight encounter smoke ok' /tmp/godot-encounter-frames.log; then
  echo "encounter frame capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/encounter-approach.png ]; then
  echo "encounter capture did not write /tmp/encounter-approach.png"
  exit 1
fi
# Sinking recaps: a fight sinking and a storm sinking, towed to port.
mkdir -p /tmp/sunk-shots
run_godot /tmp/godot-encounter-sunk-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/sunk-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --encounter-sunk
if [ ! -f /tmp/sunk-shots/encounter-recap-sunk.png ] || [ ! -f /tmp/sunk-shots/encounter-recap-sunk-full.png ]; then
  echo "encounter-sunk capture did not write /tmp/sunk-shots/encounter-recap-sunk.png"
  exit 1
fi
run_godot /tmp/godot-storm-sunk-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/sunk-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --storm-sunk
if [ ! -f /tmp/sunk-shots/storm-recap-sunk.png ]; then
  echo "storm-sunk capture did not write /tmp/sunk-shots/storm-recap-sunk.png"
  exit 1
fi
# Outcome card with a non-win receipt (Crew term).
mkdir -p /tmp/loss-outcome-shots
run_godot /tmp/godot-loss-outcome-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/loss-outcome-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --encounter-loss-outcome
if ! grep -q 'portlight loss-outcome smoke ok' /tmp/godot-loss-outcome-frames.log; then
  echo "loss-outcome frame capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/loss-outcome-shots/encounter-loss-outcome.png ]; then
  echo "loss-outcome capture did not write /tmp/loss-outcome-shots/encounter-loss-outcome.png"
  exit 1
fi
# The seam capture validates the layout before it writes. An illegal
# layout, a blank image, or a flat frame exits non-zero. This run is
# the legal plate, so it must print ok and must not report a fault.
mkdir -p /tmp/seam-shots
run_godot /tmp/godot-seam.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SEAM_DIR=/tmp/seam-shots \
  godot --display-driver x11 --rendering-driver opengl3 --path godot \
  res://scenes/harbour_seam.tscn
if ! grep -q 'harbour seam ok' /tmp/godot-seam.log; then
  echo "harbour seam capture did not report ok"
  exit 1
fi
if grep -q 'illegal layout' /tmp/godot-seam.log; then
  echo "harbour seam reported an illegal layout"
  exit 1
fi
# Expected failure. run_godot treats any non-zero exit as a job
# failure, so this wrapper records the code itself. The scene must
# take harbour_seam()'s Err path: name the fault, exit 1, write no PNG.
expect_illegal_seam() {
  local log="$1"
  shift
  set +e
  "$@" >"$log" 2>&1
  local code=$?
  set -e
  cat "$log"
  reject_renderer_errors "$log"
  if [ "$code" -ne 1 ]; then
    echo "illegal harbour seam exited ${code}, expected 1"
    exit 1
  fi
}
mkdir -p /tmp/seam-illegal
expect_illegal_seam /tmp/godot-seam-illegal.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SEAM_ILLEGAL=1 PORTLIGHT_SEAM_DIR=/tmp/seam-illegal \
  godot --display-driver x11 --rendering-driver opengl3 --path godot \
  res://scenes/harbour_seam.tscn
if ! grep -q 'pilings on a pier cell' /tmp/godot-seam-illegal.log; then
  echo "illegal harbour seam did not report pilings on a pier cell"
  exit 1
fi
if find /tmp/seam-illegal -name '*.png' | grep -q .; then
  echo "illegal harbour seam wrote a PNG"
  exit 1
fi
mkdir -p /tmp/seam-illegal-quay
expect_illegal_seam /tmp/godot-seam-illegal-quay.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SEAM_ILLEGAL=2 PORTLIGHT_SEAM_DIR=/tmp/seam-illegal-quay \
  godot --display-driver x11 --rendering-driver opengl3 --path godot \
  res://scenes/harbour_seam.tscn
if ! grep -q 'pier on a quay cell' /tmp/godot-seam-illegal-quay.log; then
  echo "illegal harbour seam did not report a pier on a quay cell"
  exit 1
fi
if find /tmp/seam-illegal-quay -name '*.png' | grep -q .; then
  echo "pier-on-quay harbour seam wrote a PNG"
  exit 1
fi
# Headless Godot cannot draw a viewport. Compare the Xvfb frames
# above to the committed shots. A stale PNG fails the job.
rm -f /tmp/chart-cutter-f7.png
run_godot /tmp/godot-art.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/chart-cutter-f7.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --art
if ! grep -q 'portlight smoke ok' /tmp/godot-art.log; then
  echo "art capture did not report ok"
  exit 1
fi
# New-game frames are 1280x800. The chart shots above stay 1280x720.
mkdir -p /tmp/newgame-shots
run_godot /tmp/godot-newgame-frames.log \
  xvfb-run -a -s "-screen 0 1280x800x24" \
  env PORTLIGHT_SHOT=/tmp/newgame-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --newgame-screen
if ! grep -q 'portlight newgame smoke ok' /tmp/godot-newgame-frames.log; then
  echo "newgame frame capture did not report ok"
  exit 1
fi
for name in newgame-title.png newgame-captains.png newgame-custom.png newgame-load.png newgame-save.png; do
  if [ ! -f "/tmp/newgame-shots/${name}" ]; then
    echo "newgame capture did not write /tmp/newgame-shots/${name}"
    exit 1
  fi
done
# Contracts frames are the play window, 1280x720, same ink check as encounter.
mkdir -p /tmp/contracts-shots
run_godot /tmp/godot-contracts-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/contracts-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --contracts-screen
if ! grep -q 'portlight contracts smoke ok' /tmp/godot-contracts-frames.log; then
  echo "contracts frame capture did not report ok"
  exit 1
fi
for name in contracts-board.png contracts-active.png contracts-abandon-armed.png contracts-recap-abandoned.png contracts-empty.png; do
  if [ ! -f "/tmp/contracts-shots/${name}" ]; then
    echo "contracts capture did not write /tmp/contracts-shots/${name}"
    exit 1
  fi
done
# Shipyard frames are 1280x720, same window as the chart.
mkdir -p /tmp/shipyard-shots
run_godot /tmp/godot-shipyard-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/shipyard-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --shipyard-screen
if ! grep -q 'portlight shipyard smoke ok' /tmp/godot-shipyard-frames.log; then
  echo "shipyard frame capture did not report ok"
  exit 1
fi
for name in shipyard-flagship.png shipyard-yard.png shipyard-fleet.png; do
  if [ ! -f "/tmp/shipyard-shots/${name}" ]; then
    echo "shipyard capture did not write /tmp/shipyard-shots/${name}"
    exit 1
  fi
done
# Journal frames are 1280x720, same window as the chart. The three
# shots scroll one overlay: chronicle, victory requirements, memories.
mkdir -p /tmp/journal-shots
run_godot /tmp/godot-journal-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/journal-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --journal-screen
if ! grep -q 'portlight journal smoke ok' /tmp/godot-journal-frames.log; then
  echo "journal frame capture did not report ok"
  exit 1
fi
for name in journal-chronicle.png journal-victory.png journal-memories.png; do
  if [ ! -f "/tmp/journal-shots/${name}" ]; then
    echo "journal capture did not write /tmp/journal-shots/${name}"
    exit 1
  fi
done
mkdir -p /tmp/harbour-shots
run_godot /tmp/godot-harbour-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/harbour-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --harbour-screen
if ! grep -q 'portlight harbour smoke ok' /tmp/godot-harbour-frames.log \
  || ! grep -q 'portlight harbour-bank smoke ok' /tmp/godot-harbour-frames.log; then
  echo "harbour frame capture did not report ok"
  exit 1
fi
for name in harbour-warehouse.png harbour-broker.png harbour-finance.png harbour-insurance.png harbour-bank.png chart-status-banked.png; do
  if [ ! -f "/tmp/harbour-shots/${name}" ]; then
    echo "harbour capture did not write /tmp/harbour-shots/${name}"
    exit 1
  fi
done
mkdir -p /tmp/crew-shots
run_godot /tmp/godot-crew-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/crew-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --crew-screen
if ! grep -q 'portlight crew smoke ok' /tmp/godot-crew-frames.log; then
  echo "crew frame capture did not report ok"
  exit 1
fi
for name in crew-roster.png crew-provisions.png crew-training.png crew-companions.png; do
  if [ ! -f "/tmp/crew-shots/${name}" ]; then
    echo "crew capture did not write /tmp/crew-shots/${name}"
    exit 1
  fi
done
# Hunt frames are 1280x720 ink overlays. The shot directory is the
# parent of PORTLIGHT_SHOT. Headless does not write these.
mkdir -p /tmp/hunt-shots
run_godot /tmp/godot-hunt-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/hunt-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --hunt-screen
if ! grep -q 'portlight hunt smoke ok' /tmp/godot-hunt-frames.log; then
  echo "hunt frame capture did not report ok"
  exit 1
fi
for name in hunt-forage.png hunt-board.png hunt-active.png hunt-confirm.png; do
  if [ ! -f "/tmp/hunt-shots/${name}" ]; then
    echo "hunt capture did not write /tmp/hunt-shots/${name}"
    exit 1
  fi
done
mkdir -p /tmp/day-report-shots
run_godot /tmp/godot-day-report-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/day-report-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --day-report-screen
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-frames.log; then
  echo "day-report frame capture did not report ok"
  exit 1
fi
for name in day-report-full.png day-report-deadline.png day-report-over-screen.png day-report-over-encounter.png; do
  if [ ! -f "/tmp/day-report-shots/${name}" ]; then
    echo "day-report capture did not write /tmp/day-report-shots/${name}"
    exit 1
  fi
done
# Captain's week footer on a real notable day (Session verbs only).
run_godot /tmp/godot-day-report-week-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/day-report-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --day-report-week
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-week-frames.log; then
  echo "day-report-week frame capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/day-report-shots/day-report-week.png ]; then
  echo "day-report-week capture did not write /tmp/day-report-shots/day-report-week.png"
  exit 1
fi
# Arrival variant (forced smoke doc after real Session sail smoke).
run_godot /tmp/godot-day-report-arrival-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/day-report-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --day-report-arrival
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-arrival-frames.log; then
  echo "day-report-arrival frame capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/day-report-shots/day-report-arrival.png ]; then
  echo "day-report-arrival capture did not write /tmp/day-report-shots/day-report-arrival.png"
  exit 1
fi
# Contract fail: pinned DUE expiry line (forced doc after the real expiry smoke).
run_godot /tmp/godot-day-report-expired-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/day-report-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --day-report-expired
if ! grep -q 'portlight day-report smoke ok' /tmp/godot-day-report-expired-frames.log; then
  echo "day-report-expired frame capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/day-report-shots/day-report-expired.png ]; then
  echo "day-report-expired capture did not write /tmp/day-report-shots/day-report-expired.png"
  exit 1
fi
mkdir -p /tmp/contract-strip-shots
run_godot /tmp/godot-contract-strip-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/contract-strip-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --contract-strip-screen
if ! grep -q 'portlight contract-strip smoke ok' /tmp/godot-contract-strip-frames.log; then
  echo "contract-strip frame capture did not report ok"
  exit 1
fi
for name in contract-strip-active.png contract-strip-urgent.png; do
  if [ ! -f "/tmp/contract-strip-shots/${name}" ]; then
    echo "contract-strip capture did not write /tmp/contract-strip-shots/${name}"
    exit 1
  fi
done
# T-N: GOLD Contract paid notice at the top of the Market box.
mkdir -p /tmp/market-paid-shots
run_godot /tmp/godot-market-paid-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/market-paid-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --market-paid-screen
if ! grep -q 'portlight trade smoke ok' /tmp/godot-market-paid-frames.log; then
  echo "market-paid frame capture did not report ok"
  exit 1
fi
for name in market-contract-progress.png market-contract-paid.png market-contract-paid-more.png market-contract-recap-paid.png market-contract-recap-paid-two.png; do
  if [ ! -f "/tmp/market-paid-shots/${name}" ]; then
    echo "market-paid capture did not write /tmp/market-paid-shots/${name}"
    exit 1
  fi
done
# Departure check panel (Famine relief late, day 18, Corsair's Rest).
mkdir -p /tmp/departure-check-shots
run_godot /tmp/godot-departure-check-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/departure-check-shots/capture.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --departure-check-screen
if ! grep -q 'portlight departure-check smoke ok' /tmp/godot-departure-check-frames.log; then
  echo "departure-check frame capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/departure-check-shots/departure-check.png ]; then
  echo "departure-check capture did not write /tmp/departure-check-shots/departure-check.png"
  exit 1
fi
if [ ! -f /tmp/departure-check-shots/departure-check-worst.png ]; then
  echo "departure-check capture did not write /tmp/departure-check-shots/departure-check-worst.png"
  exit 1
fi
if [ ! -f /tmp/departure-check-shots/chart-at-sea-first.png ]; then
  echo "departure-check capture did not write /tmp/departure-check-shots/chart-at-sea-first.png"
  exit 1
fi
# First-voyage hint after Begin; then the no-hint layout check.
run_godot /tmp/godot-chart-hint-frames.log \
  xvfb-run -a -s "-screen 0 1280x720x24" \
  env PORTLIGHT_SHOT=/tmp/chart-hint-first-contract.png \
  godot --display-driver x11 --rendering-driver opengl3 --path godot -- --first-voyage-hints
if ! grep -q 'portlight first-voyage-hints smoke ok' /tmp/godot-chart-hint-frames.log; then
  echo "chart-hint frame capture did not report ok"
  exit 1
fi
if [ ! -f /tmp/chart-hint-first-contract.png ]; then
  echo "chart-hint capture did not write /tmp/chart-hint-first-contract.png"
  exit 1
fi
# Every frame is compared; a mismatch is recorded, not fatal, so one
# run lists all moved frames with their before and after hashes. The
# step fails once, after the last comparison.
moved_frames=0
mkdir -p /tmp/moved-frames
cmp_committed() {
  local name="$1"
  local fresh="$2"
  local sum fresh_sum
  sum=$(sha256sum "docs/screenshots/${name}" | awk '{print $1}')
  if ! cmp -s "docs/screenshots/${name}" "$fresh"; then
    fresh_sum=$(sha256sum "$fresh" 2>/dev/null | awk '{print $1}')
    echo "MOVED docs/screenshots/${name} committed sha256=${sum} fresh sha256=${fresh_sum:-missing} (${fresh})"
    cp "$fresh" "/tmp/moved-frames/${name}" 2>/dev/null || true
    moved_frames=$((moved_frames + 1))
    return 0
  fi
  echo "compared docs/screenshots/${name} sha256=${sum}"
}
cmp_committed chart-1280.png /tmp/portlight-chart-1280.png
cmp_committed contracts-board.png /tmp/contracts-shots/contracts-board.png
cmp_committed contracts-active.png /tmp/contracts-shots/contracts-active.png
cmp_committed contracts-abandon-armed.png /tmp/contracts-shots/contracts-abandon-armed.png
cmp_committed contracts-recap-abandoned.png /tmp/contracts-shots/contracts-recap-abandoned.png
cmp_committed contracts-empty.png /tmp/contracts-shots/contracts-empty.png
cmp_committed harbour-warehouse.png /tmp/harbour-shots/harbour-warehouse.png
cmp_committed harbour-broker.png /tmp/harbour-shots/harbour-broker.png
cmp_committed harbour-finance.png /tmp/harbour-shots/harbour-finance.png
cmp_committed harbour-insurance.png /tmp/harbour-shots/harbour-insurance.png
cmp_committed harbour-bank.png /tmp/harbour-shots/harbour-bank.png
cmp_committed chart-status-banked.png /tmp/harbour-shots/chart-status-banked.png
cmp_committed crew-roster.png /tmp/crew-shots/crew-roster.png
cmp_committed crew-provisions.png /tmp/crew-shots/crew-provisions.png
cmp_committed crew-training.png /tmp/crew-shots/crew-training.png
cmp_committed crew-companions.png /tmp/crew-shots/crew-companions.png
cmp_committed chart-cutter-f7.png /tmp/chart-cutter-f7.png
cmp_committed hunt-forage.png /tmp/hunt-shots/hunt-forage.png
cmp_committed hunt-board.png /tmp/hunt-shots/hunt-board.png
cmp_committed hunt-active.png /tmp/hunt-shots/hunt-active.png
cmp_committed hunt-confirm.png /tmp/hunt-shots/hunt-confirm.png
cmp_committed day-report-full.png /tmp/day-report-shots/day-report-full.png
cmp_committed day-report-deadline.png /tmp/day-report-shots/day-report-deadline.png
cmp_committed day-report-over-screen.png /tmp/day-report-shots/day-report-over-screen.png
cmp_committed day-report-over-encounter.png /tmp/day-report-shots/day-report-over-encounter.png
cmp_committed day-report-week.png /tmp/day-report-shots/day-report-week.png
cmp_committed day-report-arrival.png /tmp/day-report-shots/day-report-arrival.png
cmp_committed day-report-expired.png /tmp/day-report-shots/day-report-expired.png
cmp_committed contract-strip-active.png /tmp/contract-strip-shots/contract-strip-active.png
cmp_committed contract-strip-urgent.png /tmp/contract-strip-shots/contract-strip-urgent.png
cmp_committed market-contract-progress.png /tmp/market-paid-shots/market-contract-progress.png
cmp_committed market-contract-paid.png /tmp/market-paid-shots/market-contract-paid.png
cmp_committed market-contract-paid-more.png /tmp/market-paid-shots/market-contract-paid-more.png
cmp_committed market-contract-recap-paid.png /tmp/market-paid-shots/market-contract-recap-paid.png
cmp_committed market-contract-recap-paid-two.png /tmp/market-paid-shots/market-contract-recap-paid-two.png
cmp_committed departure-check.png /tmp/departure-check-shots/departure-check.png
cmp_committed departure-check-worst.png /tmp/departure-check-shots/departure-check-worst.png
cmp_committed chart-at-sea-first.png /tmp/departure-check-shots/chart-at-sea-first.png
cmp_committed chart-hint-first-contract.png /tmp/chart-hint-first-contract.png
cmp_committed newgame-title.png /tmp/newgame-shots/newgame-title.png
cmp_committed newgame-captains.png /tmp/newgame-shots/newgame-captains.png
cmp_committed newgame-custom.png /tmp/newgame-shots/newgame-custom.png
cmp_committed newgame-load.png /tmp/newgame-shots/newgame-load.png
cmp_committed newgame-save.png /tmp/newgame-shots/newgame-save.png
cmp_committed shipyard-flagship.png /tmp/shipyard-shots/shipyard-flagship.png
cmp_committed shipyard-yard.png /tmp/shipyard-shots/shipyard-yard.png
cmp_committed shipyard-fleet.png /tmp/shipyard-shots/shipyard-fleet.png
cmp_committed journal-chronicle.png /tmp/journal-shots/journal-chronicle.png
cmp_committed journal-victory.png /tmp/journal-shots/journal-victory.png
cmp_committed journal-memories.png /tmp/journal-shots/journal-memories.png
cmp_committed encounter-galleon.png /tmp/galleon1.png
cmp_committed encounter-approach.png /tmp/encounter-approach.png
cmp_committed encounter-naval.png /tmp/encounter-naval.png
cmp_committed encounter-boarding.png /tmp/encounter-boarding.png
cmp_committed encounter-fight.png /tmp/encounter-fight.png
cmp_committed encounter-outcome.png /tmp/encounter-outcome.png
cmp_committed encounter-recap-won.png /tmp/encounter-recap-won.png
cmp_committed encounter-loss-outcome.png /tmp/loss-outcome-shots/encounter-loss-outcome.png
cmp_committed encounter-recap-sunk.png /tmp/sunk-shots/encounter-recap-sunk.png
cmp_committed encounter-recap-sunk-full.png /tmp/sunk-shots/encounter-recap-sunk-full.png
cmp_committed storm-recap-sunk.png /tmp/sunk-shots/storm-recap-sunk.png
cmp_committed harbour-seam-z100.png /tmp/seam-shots/harbour-seam-z100.png
cmp_committed harbour-seam-z072.png /tmp/seam-shots/harbour-seam-z072.png
cmp_committed harbour-seam-vertex-crop.png /tmp/seam-shots/harbour-seam-vertex-crop.png
cmp_committed quay-paving-z100.png /tmp/seam-shots/quay-paving-z100.png
cmp_committed quay-paving-z072.png /tmp/seam-shots/quay-paving-z072.png
cmp_committed flat-deck-z100.png /tmp/seam-shots/flat-deck-z100.png
cmp_committed flat-deck-z072.png /tmp/seam-shots/flat-deck-z072.png
if [ "$moved_frames" -ne 0 ]; then
  echo "${moved_frames} committed frame(s) differ from the fresh render"
  exit 1
fi
