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

Some goldens pin behaviour that is known to be wrong today, so that the fix shows up as a diff:

- `order_pricing.txt` and `order_pricing_single_units.txt` buy the same eight pelts. One order of
  four, three and one costs 226 silver. Eight orders of one cost 269.
- `same_day_round_trips.txt` buys twelve grain and sells it straight back, six times in one day.
  Four of the six round trips end five silver up.
- `dock_wait_sell_back.txt` buys a port's whole stock of pelts for 107, waits four days at the
  dock, and sells them back for 143.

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
