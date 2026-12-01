# Type balance sweep (day 60)

Seeds 1001..1030 (30 seeds), captain "Balance", 9 types x 3 strategies. Score = median over seeds of the best of the 3 strategies. Gate: within +/-15% of the field median.

Field median: **5796**

| Type | Score | vs field | Gate | Winning strategy | Spread |
|---|---:|---:|---|---|---:|
| merchant | 5271 | -9.0% | PASS | s2_contracts | 69% |
| smuggler | 7381 | +27.3% | FLAG | s2_contracts | 79% |
| navigator | 4784 | -17.4% | FLAG | s2_contracts | 69% |
| privateer | 5067 | -12.5% | PASS | s2_contracts | 64% |
| corsair | 6903 | +19.0% | FLAG | s2_contracts | 107% |
| scholar | 5796 | +0.0% | PASS | s2_contracts | 90% |
| merchant_prince | 6377 | +10.0% | PASS | s2_contracts | 70% |
| dockhand | 4280 | -26.1% | FLAG | s2_contracts | 66% |
| bounty_hunter | 8081 | +39.4% | FLAG | s2_contracts | 126% |

## Per-strategy medians

| Type | s1_cautious | s2_contracts | s3_opportunist |
|---|---:|---:|---:|
| merchant | 1405 | 5271 | 1240 |
| smuggler | 2778 | 7381 | 2817 |
| navigator | 812 | 4784 | 744 |
| privateer | 1325 | 5067 | 2551 |
| corsair | 797 | 6903 | 700 |
| scholar | 522 | 5796 | 522 |
| merchant_prince | 2337 | 6377 | 2275 |
| dockhand | 441 | 4280 | 441 |
| bounty_hunter | 776 | 8081 | 904 |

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
| s1_cautious | 0 | 0 | 270 | no |
| s2_contracts | 0 | 0 | 270 | no |
| s3_opportunist | 0 | 2 | 270 | no |
