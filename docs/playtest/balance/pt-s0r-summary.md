# Type balance sweep (day 60)

Seeds 1001..1030 (30 seeds), captain "Balance", 9 types x 3 strategies. Score = median over seeds of the best of the 3 strategies. Gate: within +/-15% of the field median.

Field median: **5563**

| Type | Score | vs field | Gate | Winning strategy | Spread |
|---|---:|---:|---|---|---:|
| merchant | 5271 | -5.2% | PASS | s2_contracts | 72% |
| smuggler | 6244 | +12.2% | PASS | s2_contracts | 100% |
| navigator | 4784 | -14.0% | PASS | s2_contracts | 72% |
| privateer | 6093 | +9.5% | PASS | s2_contracts | 67% |
| corsair | 6329 | +13.7% | PASS | s2_contracts | 102% |
| scholar | 5563 | +0.0% | PASS | s2_contracts | 91% |
| merchant_prince | 6377 | +14.6% | PASS | s2_contracts | 73% |
| dockhand | 4986 | -10.3% | PASS | s2_contracts | 78% |
| bounty_hunter | 5468 | -1.7% | PASS | s2_contracts | 92% |

## Per-strategy medians

| Type | s1_cautious | s2_contracts | s3_opportunist |
|---|---:|---:|---:|
| merchant | 1405 | 5271 | 1240 |
| smuggler | 677 | 6244 | 705 |
| navigator | 812 | 4784 | 744 |
| privateer | 2311 | 6093 | 3225 |
| corsair | 694 | 6329 | 632 |
| scholar | 487 | 5563 | 487 |
| merchant_prince | 2337 | 6377 | 2275 |
| dockhand | 616 | 4986 | 614 |
| bounty_hunter | 302 | 5468 | 617 |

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
| s1_cautious | 0 | 13 | 270 | no |
| s2_contracts | 0 | 2 | 270 | no |
| s3_opportunist | 0 | 16 | 270 | no |
