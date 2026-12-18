# Weird Rules backtest

- League of Fantasy Fanatics(LAFF) 2026: weeks 1-14 (14 weeks, 84 matchups)
- League of Fantasy Fanatics(LAFF) 2025: weeks 1-14 (14 weeks, 84 matchups)

Every rule is scored on every week (not just the week it would be drawn), so each row is a whole season's worth of evidence.

## Rules

Flip = winner differs from normal scoring. Tiebreak = the rule tied and normal scoring decided it (Slot Battles: equal slots). Flags compare each rule with the normal-scoring baseline over the same games. r = correlation, across teams, between rule win% and normal win% (1 = the rule changes nothing about who is good, below 0 = it rewards the bad teams).

| Rule | Games | Flip | Tiebreak | Ties | Avg score | Min | Max | Zero scores | Median margin | Best / worst record | r | Export ok | Flags |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| *Normal scoring (baseline)* | 168 | - | - | - | 142.9 | 60.9 | 232.6 | - | - | 12-2 / 3-11 | 1.00 | - | |
| Opposite Day | 168 | 92% | 0% | 0 | 147.4 | 82.9 | 232.6 | 0% | 23.2 | 11-3 / 2-12 | -0.88 | yes |  |
| Highlander | 168 | 27% | 1% | 0 | 28.4 | 13.4 | 55.4 | 0% | 6.2 | 12-2 / 4-10 | 0.63 | yes |  |
| Weakest Link | 168 | 33% | 2% | 0 | 3.2 | -2.8 | 11.5 | 15% | 2.6 | 10-4 / 3-11 | 0.57 | yes | 15% of teams score 0 |
| Robin Hood | 168 | 23% | 0% | 0 | 142.9 | 77.7 | 221.3 | 0% | 20.7 | 12-2 / 4-10 | 0.69 | yes |  |
| Slot Battles | 168 | 22% | 1% | 0 | 5.5 | 1.0 | 10.0 | 0% | 3.0 | 11-3 / 3-11 | 0.57 | yes |  |
| The Price Is Right (target 100) | 168 | 99% | 0% | 0 | 142.9 | 60.9 | 232.6 | 0% | 21.9 | 11-3 / 2-12 | -0.99 | yes |  |
| The Price Is Right (target 130) | 168 | 90% | 0% | 0 | 142.9 | 60.9 | 232.6 | 0% | 21.9 | 11-3 / 2-12 | -0.80 | yes |  |
| The Price Is Right (target 145) | 168 | 72% | 0% | 0 | 142.9 | 60.9 | 232.6 | 0% | 21.9 | 10-4 / 1-13 | -0.56 | yes |  |
| The Price Is Right (target 160) | 168 | 43% | 0% | 0 | 142.9 | 60.9 | 232.6 | 0% | 21.9 | 12-2 / 2-12 | 0.02 | yes |  |
| TD or Bust | 168 | 20% | 0% | 0 | 58.3 | 8.4 | 125.6 | 0% | 17.1 | 12-2 / 4-10 | 0.56 | yes |  |
| Yards Only | 168 | 21% | 0% | 0 | 85.7 | 49.9 | 119.7 | 0% | 14.2 | 13-1 / 3-11 | 0.65 | yes |  |
| Ground and Pound | 168 | 33% | 0% | 0 | 47.7 | 5.2 | 106.0 | 0% | 15.6 | 11-3 / 2-12 | 0.34 | yes |  |
| First Down Machine | 168 | 26% | 1% | 0 | 79.9 | 40.7 | 122.0 | 0% | 13.8 | 12-2 / 3-11 | 0.68 | yes |  |
| Air Raid | 168 | 22% | 0% | 0 | 115.2 | 48.5 | 204.1 | 0% | 24.1 | 12-2 / 3-11 | 0.52 | yes |  |
| Volume Week | 168 | 29% | 0% | 0 | 127.5 | 79.4 | 180.6 | 0% | 20.2 | 13-1 / 3-11 | 0.54 | yes |  |
| Spotlight (QB) | 168 | 21% | 0% | 0 | 206.1 | 99.2 | 362.4 | 0% | 37.6 | 12-2 / 4-10 | 0.60 | yes |  |
| Spotlight (RB) | 168 | 19% | 0% | 0 | 214.2 | 79.3 | 357.8 | 0% | 39.0 | 12-2 / 3-11 | 0.68 | yes |  |
| Spotlight (WR) | 168 | 21% | 0% | 0 | 230.8 | 100.3 | 424.3 | 0% | 47.7 | 11-3 / 3-11 | 0.46 | yes |  |
| Spotlight (TE) | 168 | 19% | 0% | 0 | 168.6 | 64.1 | 284.5 | 0% | 30.1 | 13-1 / 1-13 | 0.75 | yes | more lopsided than normal (spread x1.27) |
| Spotlight (K) | 168 | 15% | 0% | 0 | 161.0 | 70.7 | 264.4 | 0% | 24.6 | 11-3 / 3-11 | 0.78 | yes |  |
| Spotlight (DEF) | 168 | 14% | 0% | 0 | 162.6 | 67.9 | 257.6 | 0% | 32.6 | 11-3 / 3-11 | 0.72 | yes |  |
| Road Warriors | 168 | 30% | 0% | 0 | 175.8 | 64.4 | 355.4 | 0% | 44.2 | 10-4 / 5-9 | 0.42 | yes |  |
| Garbage Time | 168 | 44% | 0% | 0 | 57.0 | 2.1 | 136.2 | 0% | 25.5 | 11-3 / 3-11 | 0.34 | yes |  |
| Winners Only | 168 | 32% | 0% | 0 | 85.0 | 9.1 | 166.6 | 0% | 32.4 | 10-4 / 3-11 | 0.15 | yes |  |
| Team Spirit | 168 | 35% | 2% | 0 | 261.0 | 168.0 | 380.0 | 0% | 34.0 | 12-2 / 2-12 | 0.31 | yes |  |
| Prime Time | 168 | 27% | 0% | 0 | 211.2 | 86.8 | 434.1 | 0% | 51.9 | 12-2 / 5-9 | 0.61 | yes |  |
| Late-Round Heroes | 168 | 20% | 0% | 0 | 245.5 | 101.8 | 395.6 | 0% | 43.8 | 12-2 / 3-11 | 0.53 | yes |  |
| Rookie Week | 168 | 7% | 0% | 0 | 149.4 | 60.9 | 254.9 | 0% | 27.3 | 11-3 / 3-11 | 0.87 | yes | barely changes results |
| Division Rivals | 168 | 19% | 0% | 0 | 185.9 | 85.2 | 306.2 | 0% | 39.6 | 12-2 / 4-10 | 0.75 | yes |  |
| Mutually Assured Destruction | 168 | 23% | 0% | 0 | 102.9 | 21.0 | 232.6 | 0% | 24.5 | 12-2 / 3-11 | 0.79 | yes |  |
| FLEX Captain | 168 | 27% | 0% | 0 | 99.3 | 34.2 | 195.4 | 0% | 26.8 | 11-3 / 2-12 | 0.48 | yes |  |
| Jersey Roulette (odd) | 168 | 28% | 0% | 0 | 73.5 | 15.1 | 161.5 | 0% | 25.6 | 12-2 / 0-14 | 0.45 | yes | more lopsided than normal (spread x1.38) |
| Jersey Roulette (even) | 168 | 38% | 0% | 0 | 79.3 | 14.9 | 170.4 | 0% | 27.2 | 13-1 / 1-13 | 0.21 | yes | more lopsided than normal (spread x1.55) |
| Scrabble Week | 168 | 21% | 0% | 0 | 164.4 | 67.2 | 282.2 | 0% | 31.3 | 13-1 / 3-11 | 0.60 | yes |  |

## Data checks

- Starters checked: 3694 across 28 weeks
- Not in Sleeper's player map: 0
- No NFL team: 0
- Offensive starters with no nflverse id: 0 
- Scored in Sleeper but no nflverse row: 0 
- Sleeper points vs points rebuilt from nflverse stats, off by more than 0.5: 6 of 3694
  - DJ Moore wk1: Sleeper 8.60, nflverse 10.60
  - Jalen Coker wk8: Sleeper 9.60, nflverse 11.60
  - Rachaad White wk9: Sleeper 6.90, nflverse 8.90
  - Josh Downs wk9: Sleeper 15.70, nflverse 17.70
  - Jalen Hurts wk14: Sleeper 0.40, nflverse 2.40
  - Caleb Williams wk6: Sleeper 19.88, nflverse 20.38
- 2026: NFL weeks with 6+ teams on bye (Jersey Roulette redraws): wk11 (6); backtested weeks with games lacking a final score: []
- 2025: NFL weeks with 6+ teams on bye (Jersey Roulette redraws): wk8 (6); backtested weeks with games lacking a final score: []

## Draw checks

- 2000 seeded seasons drawn (2026 season, weeks 1-17, playoffs from week 15, Chaos Bowl week 18): 0 constraint violations; 178 Jersey Roulette redraws in total

Example season (seed 2026):

- Week 1: Ground and Pound
- Week 2: First Down Machine
- Week 3: The Price Is Right
- Week 4: Slot Battles
- Week 5: Highlander
- Week 6: Prime Time
- Week 7: Late-Round Heroes
- Week 8: Team Spirit
- Week 9: Scrabble Week
- Week 10: Division Rivals
- Week 11: Opposite Day
- Week 12: FLEX Captain
- Week 13: Robin Hood
- Week 14: Spotlight (DEF)
- Week 15: Yards Only
- Week 16: Road Warriors
- Week 17: Mutually Assured Destruction
- Week 18: Rookie Week, free-for-all
