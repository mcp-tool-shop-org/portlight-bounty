# Shipped-rules goldens

`parity/scripts` and `parity/golden` check this port against the Python game. Those scripts run in
Python-compatible mode. The game itself runs with that mode off, and the rules it then uses
(curved order pricing, the pending-duel freeze, duel standing, weapon ownership checks, contract
reputation, crew that will not desert below the ship's minimum) have no Python to compare with.

This folder pins those rules.

| Folder | What it holds |
|---|---|
| `scripts/` | Scripts that carry the marker line `# v0.3.2`, which turns the shipped rules on |
| `golden/` | The snapshot each script ends on, written by this port |

## What a golden here means

Every golden is labelled `"_source": "rust-shipped-rules"`. It was written by the Rust simulation,
not by Python. So it does not show that a rule is right. It shows when a rule changes, in a diff a
reviewer can read.

Three goldens first pinned behaviour that was wrong, so that the fix would show up as a diff. It
did, and they now pin the fixed rules:

- `order_pricing.txt` and `order_pricing_single_units.txt` buy the same eight pelts, as orders of
  four, three and one, and as eight orders of one. Both cost 190 silver. They cost 226 and 269.
- `same_day_round_trips.txt` buys twelve grain and sells it straight back, six times in one day.
  Every round trip loses silver, more each time as the port's flood penalty builds: 550 silver
  ends at 458. Four of the six used to end five silver up.
- `dock_wait_sell_back.txt` buys a port's whole stock of pelts for 190, waits four days at the
  dock, and sells them back for 94. They cost 107 and sold back for 143.

A golden shows one case. The rule behind it is tested for every port, good and captain type in
`crates/portlight-sim/src/session_order_pricing_tests.rs`.

## Running and updating

`cargo test -p portlight-sim --test shipped_rules` runs every script and compares it with its
golden. It also checks that each script ends differently when the marker is taken out, so a script
that stops exercising a shipped rule is caught.

When a rule changes on purpose, write the goldens again and review the diff:

```
PORTLIGHT_BLESS_SHIPPED=1 cargo test -p portlight-sim --test shipped_rules
git diff parity/shipped/golden
```

CI never sets that variable. The test is compiled out of a `python-base` build, because the shipped
rules include the Rust tuning.

## Adding a script

1. Put the marker `# v0.3.2` on a line of its own, then a comment that says what the script pins.
2. A script stops at its first refused command, so a refusal has to be the last line.
3. Write the golden with the command above and read it before committing.
