# Playtest sheet for the combination levels

Nobody has played the levels listed here, and none of their screens has been looked at on a real display. Every claim in `docs/07-combinations.md` comes from the simulation and from reader models that stand in for a player. This sheet says what to look for, so that a playtest can confirm or contradict those claims. Fill in one row per level and per screen.

Run the game with `cargo run --release` and open the Combinations chapter. Levels unlock in order (the level before it in the list, and the levels it needs); do not press `U`, which unlocks everything and lets later levels be finished out of order. The rows show ids, so use the ids in the tables below.

## What to record for each level

| field | what to write |
|---|---|
| found the informed strategy | yes / no. Did the player work out what the level wants (scout, then cancel, then choose; or scan the dial settings) without being told? |
| attempts to the first win | how many attempts (scout levels) or launches (the others) until the first success |
| time to the first win | minutes from opening the level |
| solved by guessing | could the level be won by trying options without reading any evidence? If so, how many tries did it take? |
| where the player was lost | the screen, the control or the sentence that confused them |
| hints | which hint they opened, and whether it helped |

## What would count as a problem

- A level won by guessing in a handful of tries. The scout levels need three right choices in a row, so a random guesser among eight options should almost never win; a dial or slot level with 13 settings, of which 3 win, can be won by scanning the dial, and that is intended. What is not intended is a level where the second or third try at random always works.
- A player who reads the evidence correctly and still cannot tell which option to choose (the reader models claim the evidence is enough, with an estimate error of 0.3).
- A control that does nothing the player can see (a dial that changes no arrow, a slot that changes no flight).
- A hint that states the answer, or one that is wrong for the level.

## Screens to check on a real display

| screen | check |
|---|---|
| Combinations select screen (43 levels, two pages) | Three columns under eight headings: 14 rows on the left, 14 in the middle, 13 on the right on page 1, and two one-level groups on page 2. Each row starts with the level's id (`cmb-N`), then the title; the objective line is dropped where the rows are under 40 px (the left column) and cut with "..." when too long. Point at any row: its id, title and full objective, and for a locked row the reason, appear next to the Back button at the bottom, and must not run off the 800 px window. Nothing overlaps the Back button. The order of the rows is the order of play and is not the numeric order of the ids (the 11th row is `cmb-23`). |
| Scout levels with several choices (`cmb-20`, `cmb-21`, `cmb-25`) | One group of numbered buttons per choice, a Commit button, and the result text. Nothing is cut off at the bottom of the panel. The selected buttons are outlined. |
| Scout levels with one choice (`cmb-14`, `cmb-15`, `cmb-17`) | The numbered release slots or the source sites are drawn on the field and match the buttons. Keys 1 to 9 pick an option. |
| Scout + Tempo levels (`cmb-19`, `cmb-29`) | The background pulses (the field is drawn at the clock under it). A timeline under the field has a dot for each launch time; clicking it picks the nearest one and the field jumps to that time; the panel says "Selected: X s" with earlier/later buttons (Left/Right) and "Launch at X s (Enter)". After the launch the timeline marks the winning times green and a missed pick with a cross. Check that the caption under the timeline fits the window and that the timeline is readable on a small display. |
| Dial rows (`cmb-22`, `cmb-23`, `cmb-24`) | 13 numbered buttons in rows (5 per row on the Steer screen, 7 on the Synchronize and Tempo screens); the field's arrows change when the dial changes; the Steer dial is locked after the first beat. |
| Test-then-report screen (`cmb-27`) | The field is not drawn. A timeline with the test phase as the cursor, result marks (triangle reached, cross missed) and a blue band for the interval to report; two edges moved with -0.25 / +0.25 buttons; a Test launch button (Space) and a Report button (Enter); "Tests left"; after the report the true interval in green under the band, and Next (R) for the next attempt. Check that the buttons are comfortable for moving an edge by several seconds, and that the result list and the true interval are readable. |
| Test-then-forecast screen (`cmb-26`) | The spiral field is drawn with its four corner exits. The intensity slider has red bars around the three intensities that cannot be tested (0.7 each side, about half of the slider in all), and the line under it says how many of the four test runs are used. Running at a red mark is refused with a message and does not use a run; a fifth run is refused. Below the runs list are three rows, each with the forecast intensity on the left and the buttons A, B, C, D, none on its right, and a Submit forecast button that is enabled only when all three are chosen and two runs are made. A wrong forecast says so without a count; New forecast gives three different intensities and clears the runs. The result message is drawn at the bottom of the field, not in the panel. Check that all three rows and the Submit forecast button are fully visible above the Hint and Reset buttons (they were not in the first version), that the message does not overlap anything, that the five buttons of a row are readable, and that the red marks match the intensities named in the question. |
| Drone release row (`cmb-28`) | 25 buttons labelled with the release in seconds, in rows of 7; the drone's path and "A arrives X s" label change with the release; the buttons are locked once the first beat is played. |
| Start slots with a source (`cmb-32`) | Thirteen numbered markers in one column at the left (about 24 px apart) and thirteen buttons above the source kinds; a click on a marker changes the start and places nothing; a placed source stays. |
| Start slots (`cmb-10`) | Thirteen numbered markers on the field (slot 1 off the line, slots 2 to 13 in a row, about 27 px apart); clicking a marker (the nearest one within reach is taken) or a button in the panel moves probe B's start. The panel buttons wrap into two rows of seven and must stay inside the panel. |

## Levels

| level | pair | what a good play looks like |
|---|---|---|
| `cmb-45` Dead Reckoning | Survey + Predict + Experiment | Scout, find which of the three marked places holds the source, then call the exit at the asked setting. Record whether the player copies a neighbouring setting, notices a regular pattern between settings, or reads the arrows at the asked setting after spending the scouts. |
| `cmb-40` Trim and Nudge | Survey + Steer + Experiment | Scout, locate the source, choose a gust and a dial setting. Record whether the player uses the dial preview and sees that both choices depend on the source. |
| `cmb-39` Launch and Nudge | Survey + Steer + Tempo | Scout, locate the source, choose a launch phase and a gust plan together. Record whether the player understands that both depend on the source. |
| `cmb-44` Which Lane, Which Moment | Survey + Position + Tempo | Scout, find the source, pick a start and a launch phase. Answers by hidden source: start 1 and 11 s; start 2 and 3 s; start 3 and 8 s. Record whether the player uses the timeline, and whether 11 s and 0 s are told apart. |
| `cmb-32` Under the Divider | Position + Shape | Launch from a few starts with nothing placed, pick the run that passes closest below the target, and push it up with a source. Record the slot tried, and whether the player ever wins from slot 10 or 11. |
| `cmb-46` Three Launches | Predict + Tempo | Test three launch times, then forecast the exit at three refused ones. Record the three times chosen (spread or bunched), whether the player uses the height within an exit, and the number of sets used. |
| `cmb-47` Brace and Time | Survey + Shape + Synchronize | Scout, add a source at one of three spots, pick B's delay. Record scouts used, and whether the player reads the spot and delay as one decision or two. |
| `cmb-38` Where and When | Survey + Synchronize + Position | Scout from B's starts, find the source, then pick B's start and delay. Answers by hidden source: start 1 and -5.5 s; start 2 and -0.7 s; start 3 and +1.3 s. Record whether the player changes the start, and whether -0.7 and 0 are told apart. |
| `cmb-10` Route and Rendezvous | Synchronize + Position | Release both probes from the first marker and read the timeline: no delays work. Try the other markers: three neighbouring ones out of thirteen can work. |
| `cmb-14` Scout, Then Release | Survey + Position | Fly one or two scouts, find the source from the push arrows, release from a slot on the side that bends the probe back. |
| `cmb-15` Cancel It | Survey + Shape | Read the kind from the arrows, add the opposite kind at the same place. |
| `cmb-16`, `cmb-18` | Survey + Predict | Locate the source, picture the probe's flight, call the exit. `cmb-18` has a swirl in the background. |
| `cmb-17` Scout, Then Steer | Survey + Steer | Locate the source, choose the gust plan that cancels its push. |
| `cmb-19` Scout, Then Time It | Survey + Tempo | Scouts fly from phase 0; choose the launch phase that lets the pulse and the source carry the probe to the target. |
| `cmb-27` Edge of the Window | Experiment + Tempo | Scan the cycle a few seconds apart until a launch reaches the target, then test between a hit and a miss to find each edge, then report both edges. |
| `cmb-26` Test, Then Forecast | Experiment + Predict | Test four intensities spread over the range, watch where each run leaves the field (it turns steadily as the intensity grows, and a run that leaves between exits still shows how far), then forecast the exit at the three intensities the rig refuses. A wrong answer gives a new set. Testing right next to the refused bands and copying the exit should fail, and one test in each part of the range, placed without care, should succeed; the second play (tests at 1.62, 3.28, 5.16) failed the old sets, so check this one. |
| `cmb-34` Stir to See | Experiment + Survey | Find out whether the player notices that scouts at the default setting feel nothing, which setting reaches which ring, and that the start matters. Record how many scouts they use per attempt, whether they guess before scouting, and whether the rings read as "the hidden repeller may be here". |
| `cmb-33` Same Push, Elsewhere | Predict + Shape | Test both kinds, notice that moving a source left or right changes nothing, then reason about the three heights you cannot test. Record which heights were tested, whether the red bands read as "refused here and mirrored", and whether a set was passed by guessing. |
| `cmb-29` Scout, Then Time It II | Survey + Tempo | As `cmb-19`, but the sources are of both kinds and the launch phases are half a second apart: read the kind from the arrows, then aim at the middle of a stretch of good phases. |
| `cmb-20` Cancel and Launch | Survey + Shape + Position | Scout and cancel as in `cmb-15`, then choose a release slot that the visible swirl carries to the target. |
| `cmb-21` Cancel and Steer | Survey + Shape + Steer | Scout and cancel, then choose the gust plan that corrects the visible flight. |
| `cmb-30` Pick the Lane | Survey + Shape + Position | Scout the source and add the source that softens it most; this time the right slot depends on the source, so read where it is for the slot too. |
| `cmb-25` Cancel and Dial | Survey + Shape + Experiment | Scout and cancel, then choose the dial setting that carries the probe onto the target. |
| `cmb-22` Set the Dial, Then Steer | Steer + Experiment | Scan the dial settings, watching the arrows and a gust-free run, then spend the single gust. |
| `cmb-23` Dial and Rendezvous | Synchronize + Experiment | Find the dial setting at which the two arrival windows come within reach, then line them up with the delays. |
| `cmb-28` Meet the Drone | Steer + Synchronize | Compare when the drone arrives with when your probe would arrive with no gust, choose the release that brings them closest, then spend the gust. |
| `cmb-24` Dial and Time It | Tempo + Experiment | Scrub the clock at each of the thirteen dial settings and look for a stretch of the cycle that reaches the target; none exists at the first setting. Three neighbouring settings work; the lowest of them has the wide stretch, the other two only a fraction of a second. First play took 41 launches without hints and a second, with the hints, 15 (one player, solved at button 9 and 6.8 s, possibly by luck): check how many launches a player needs with the hints and whether the Tempo panel (dial caption, launch history, result message) is clear of overlaps. |

## Answer key (spoilers)

Dial and slot levels. Buttons are numbered in the order the screen lists them; the dial list is 1.0 (the default) first and then the other values in ascending order.

| level | winning buttons |
|---|---|
| `cmb-32` | slot 12 with a repeller near (1.6, -1.6); slot 11 with a repeller near (1.0, -1.9); slot 10 only with an attractor near (2.8, 0.5) |
| `cmb-46` | by forecast set: A, D, C at 6.25, 8.5, 11.25 s; A, B, D at 0.75, 6.75, 10.25 s; B, A, D at 0.0, 6.0, 8.25 s |
| `cmb-10` | slots 9, 10 or 11 (with suitable delays); slot 10 has by far the widest set of delays |
| `cmb-22` | dial buttons 3, 4 and 5 (values 0.2, 0.4 and 0.6) |
| `cmb-23` | dial buttons 3, 4 and 5 (values 0.2, 0.4 and 0.6) |
| `cmb-24` | dial button 9 (value 1.6) with a launch at 4.9 to 7.85 s; buttons 10 (1.8, launch at 2.55 to 2.6 s) and 11 (2.0, launch at 1.7 s) also work, within a fraction of a second |
| `cmb-28` | releases 0.5, 1.0 and 1.5 s (with a suitable gust; at 1.0 s only one gust plan works) |
| `cmb-27` | the true interval, as the phases the player sees, for each hidden shift: shift 0: 2.2 to 5.5 s; 2.4: 11.8 to 3.1 s (round the end of the cycle); 4.8: 9.4 to 0.7 s; 7.2: 7.0 to 10.3 s; 9.6: 4.6 to 7.9 s (a report is right within 0.4 s on both edges) |
| `cmb-26` | the right forecasts for the six sets in order of play (set 1 comes first and each New forecast moves to the next set, wrapping after the sixth; `none` = leaves between exits): 1: 0.68 B, 5.62 A, 7.47 none; 2: 0.57 B, 3.84 D, 5.83 A; 3: 3.69 D, 5.83 A, 7.67 none; 4: 0.67 B, 2.59 C, 4.32 none; 5: 0.72 B, 2.69 C, 7.61 none; 6: 1.56 none, 3.63 D, 5.94 A |

Scout levels. The hidden source changes every attempt and is never the one just used. For each possible source, the options that win (labels as on the screen: a number, an exit letter, or "source-slot", "source-plan" or "source-dial" for the multi-step levels, where sources 1 to 4 are repellers and 5 to 8 attractors at the same four places).

| level | hidden source | winning options |
|---|---|---|
| `cmb-45` | repeller at (-0.17, 1.7) | setting 1: C; 3: B; 5: A |
| | repeller at (-2.4, -1.9) | setting 1: B; 3: D; 5: C |
| | attractor at (0.43, -2.14) | setting 1: D; 3: C; 5: B |
| `cmb-40` | repeller at (-1, -2) | gust 3 with dial button 2 (x0.25) |
| | attractor at (-1, 2.3) | gust 2 with dial button 4 (x2) |
| | attractor at (0.5, -0.9) | gust 1 with dial button 3 (x1.5) |
| `cmb-39` | repeller at (0.9, 0.7) | 3 to 6 s with plan 1 |
| | attractor at (-2.5, 0.7) | 3, 4, 5 or 7 s with plan 3 |
| | attractor at (-0.8, -0.7) | 8 to 10 s with plan 4 |
| `cmb-14` | attractor at (-1.40, 2.48) | slot 3 or 4 |
| | attractor at (-2.28, -1.02) | slot 2 |
| | attractor at (-0.57, -2.33) | slot 1 or 5 |
| `cmb-15` | attractor at (-2.17, 1.26) | source 1 |
| | repeller at (0.59, 0.63) | source 7 or 8 |
| | attractor at (2.22, 0.56) | source 3 or 4 |
| `cmb-16` | repeller at (-0.38, -1.43) | exit B |
| | attractor at (-2.06, 1.64) | exit A |
| | attractor at (0.91, -0.68) | exit C |
| `cmb-17` | attractor at (0.48, -1.83) | plan 1 |
| | attractor at (0.52, 1.24) | plan 2 |
| | repeller at (1.71, -1.47) | plan 4 |
| `cmb-18` | attractor at (1.10, -0.58) | exit D |
| | repeller at (1.16, -1.87) | exit C |
| | repeller at (-1.40, 0.55) | exit B |
| `cmb-19` | attractor at (-1.84, 2.21) | launch at 6 s |
| | attractor at (-1.81, 0.61) | launch at 2 s |
| | attractor at (-2.68, -2.06) | launch at 4 s |
| `cmb-29` | repeller at (-2.00, 1.00) | launch at 0.5 to 2.0 s |
| | repeller at (2.00, -2.00) | launch at 9.5 to 11.5 s |
| | attractor at (-3.00, 0.00) | launch at 5.5 to 7.0 s |
| `cmb-34` | repeller at (-2.50, 1.25) | exit E; felt at setting 4 from the front of the strip |
| | repeller at (1.50, 2.00) | exit D; felt at setting 3 |
| | repeller at (3.00, 0.25) | exit B; felt at setting 2 |
| `cmb-33` | set 1 (in the order dealt) | gates E, F, A |
|  | set 2 (in the order dealt) | gates A, C, F |
|  | set 3 (in the order dealt) | gates B, F, G |
|  | set 4 (in the order dealt) | gates F, C, G |
|  | set 5 (in the order dealt) | gates G, E, B |
|  | set 6 (in the order dealt) | gates F, A, G |
| `cmb-20` | attractor at (-2.29, 1.20) | 1-4, 1-5, 1-6 or 3-3 |
| | repeller at (-0.88, 0.28) | 6-4, 6-5 or 6-6 |
| | attractor at (1.96, 1.40) | 4-4, 4-5 or 4-6 |
| `cmb-21` | repeller at (-2.13, -1.45) | 5-3, 5-4 or 6-3 |
| | repeller at (0.48, -1.51) | 7-3 or 7-4 |
| | attractor at (2.33, 0.00) | 4-3 or 4-4 |
| `cmb-30` | repeller at (-1.00, 0.00) | 6-7 or 6-8 |
| | attractor at (-2.00, 2.00) | 6-5 or 7-6 |
| | attractor at (0.00, -1.00) | 1-5, 2-5, 2-6, 3-5, 3-6, 3-7 or 3-8 |
| `cmb-25` | attractor at (-1.06, 0.73) | 2-2, 2-3 or 4-4 |
| | repeller at (0.82, 0.11) | 7-2 or 7-3 |
| | attractor at (1.89, -1.74) | 4-2 or 4-3 |

In `cmb-20`, `cmb-21` and `cmb-25` the second part of each winning option is nearly the same for every source (the visible field decides it; `cmb-20` has one exception, 3-3, and `cmb-25` one, 4-4), and only the first part, the cancelling source, depends on the scouting. If a playtester finds the second part by trial in the first attempt and then only has to scout, that is the expected play, and the level then tests one decision of the three. Whether that is acceptable is a design question for the owner of the plan.
