# Brief: gods and ties together (row 76)

Read first: `CLAUDE.md`, `/home/user/wt/BRIEF_M5.md`, `/home/user/wt/BRIEF_M4.md` (laws, rules, report format), gates in
`/home/user/wt/m3/docs/GATES.md`, `B5` in `/home/user/wt/m3/BLOCKERS.md`.

You own `crates/kepler-sim` on the branch you are given. It holds gods (belief, rival, shrines) and ties (friends, grudges,
feuds). New worlds will have BOTH on. Do this, in this order, one commit each, tests green at every commit:

1. **Old gates with both on.** With ties on two old gates were red: works W1 (snow 5 of 10, needs 8; woods exactly 8) and G6
   coverage in the valley (nobody ever sees the granary empty). Find the mechanism (who gives, who works, who stays) and mend
   that. Never touch a limit, a seed list or a gate's wording. Tune on seeds 11 to 30, judge on 1 to 30, so that a pass is not
   luck. Worlds without gods and ties must keep the hash of 1.1.
2. **A rival with more than one idea.** 93 % of its deeds are grain and silver, 26 of 5,460 are strikes, no shrine of fear is
   built to it. It should pick by what the village lives through, by what the player does and by its own character for this
   world, at the same prices, knowing only what a player can see. Aim: no kind of deed above 60 % over 40 centuries, some
   worlds where it rules by fear. B2 to B5 must hold, and B5 should sit near the middle, not at an edge.
3. **The log.** With gods a century's log is 61 % longer than the same player's deeds in a world without gods; the limit was
   25 %. Point 2 should lower it. Look at which kinds of events make up the rest and join what is one thing told many times
   (causes and ledgers stay exact; worlds without gods keep their hash). If you reach 25 %, assert the first comparison again
   beside the present one. If not, report both numbers; do not change the baseline or the limit.
4. **Time.** CPU of a century with both on against both off: report it. Limit 1.25.

Machine: 4 cores shared with four others. `CARGO_BUILD_JOBS=2`, at most 2 test threads, only the tests you need while you work,
the whole `kepler-sim` suite at the end of each point. No measuring run over ten minutes unless the gate itself is one.
You have about three hours. Hand back after point 1 if it alone took that long; say what is left.
Report: numbers per gate with both on, what you changed and why, tests you changed and why, what is still dull or unfair.
