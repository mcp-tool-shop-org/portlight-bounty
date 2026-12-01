# Type balance sweep (day 60)

Seeds 1001..1030 (30 seeds), captain "Balance", 9 types x 3 strategies. Score = median over seeds of the best of the 3 strategies. Gate: within +/-15% of the field median.

Field median: **5770**

| Type | Score | vs field | Gate | Winning strategy | Spread |
|---|---:|---:|---|---|---:|
| merchant | 5770 | +0.0% | PASS | s2_contracts | 78% |
| smuggler | 7620 | +32.0% | FLAG | s2_contracts | 83% |
| navigator | 5153 | -10.6% | PASS | s2_contracts | 76% |
| privateer | 4722 | -18.1% | FLAG | s2_contracts | 58% |
| corsair | 7382 | +27.9% | FLAG | s2_contracts | 116% |
| scholar | 5701 | -1.1% | PASS | s2_contracts | 91% |
| merchant_prince | 6477 | +12.2% | PASS | s2_contracts | 73% |
| dockhand | 4319 | -25.1% | FLAG | s2_contracts | 68% |
| bounty_hunter | 7634 | +32.3% | FLAG | s2_contracts | 119% |

## Per-strategy medians

| Type | s1_cautious | s2_contracts | s3_opportunist |
|---|---:|---:|---:|
| merchant | 1446 | 5770 | 1268 |
| smuggler | 2837 | 7620 | 2805 |
| navigator | 813 | 5153 | 763 |
| privateer | 1319 | 4722 | 2549 |
| corsair | 851 | 7382 | 680 |
| scholar | 445 | 5701 | 445 |
| merchant_prince | 2261 | 6477 | 2291 |
| dockhand | 394 | 4319 | 372 |
| bounty_hunter | 737 | 7634 | 847 |

## Completion rates

- s2_contracts: a contract completed on 268/270 runs (gate: at least 98%).
- s3_opportunist: a bounty claimed on 60/270 runs (reported, not gated). The opportunist hunts only if armed or holding at least 1000 silver.

## Bounty edge (s3_opportunist)

| Type | Claim seeds | Claims | Bounty silver | Silver per run | vs privateer |
|---|---:|---:|---:|---:|---:|
| merchant | 0/30 | 0 | 0 | 0 | 0.00x |
| smuggler | 0/30 | 0 | 0 | 0 | 0.00x |
| navigator | 0/30 | 0 | 0 | 0 | 0.00x |
| privateer | 30/30 | 115 | 18410 | 613 | 1.00x |
| corsair | 0/30 | 0 | 0 | 0 | 0.00x |
| scholar | 0/30 | 0 | 0 | 0 | 0.00x |
| merchant_prince | 0/30 | 0 | 0 | 0 | 0.00x |
| dockhand | 0/30 | 0 | 0 | 0 | 0.00x |
| bounty_hunter | 30/30 | 114 | 22798 | 759 | 1.24x |

## Game over by strategy

| Strategy | Game over | Busts (net worth < 200) | Runs | Broken bot (>20%) |
|---|---:|---:|---:|---|
| s1_cautious | 0 | 11 | 270 | no |
| s2_contracts | 0 | 0 | 270 | no |
| s3_opportunist | 0 | 16 | 270 | no |
