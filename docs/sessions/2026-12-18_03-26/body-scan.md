# Body scan of sessions/2026-12-18_03-26-24_490/recordings/2026-12-18_03-26-25_676/tracking.jc3trk

103815 camera samples measured, each the active camera's tick pose against the `Final` pose pass of the same tick; skipped 1 without a camera, 101 in the loading view, 1695 in UI mode, 459 without a recent pose pass, and 0 whose pass holds no torso (a drawn body stretched past the recording's range). 816 flagged (0.79%), in 45 episodes: 3 clip, 13 obscure, and 29 both.

A sample clips when the eye's clearance from the torso, a leg, or an upper arm is under +0.000 m (negative inside) and at least 5% of a 9 by 7 ray grid across the central 70 by 50 degrees of the view looks through the body's inside (a ray that starts inside, or enters within the 0.02 m near plane, and goes on through 0.05 m or more of it). It is obscured when at least 15% of the grid first meets the torso or a leg within 1.00 m and sees its inside, points no more than 15 degrees below the horizon, meets it within 0.10 m of the eye, or meets the torso's back (a surface facing within 45 degrees of straight back): looking down at one's own chest and legs does none of these. The eye in the neck ignores the capsules that reach into it. Flagged samples up to 0.30 s apart are one episode.

## By mode

| Mode | Samples | Flagged | Flagged % | Episodes |
|---|---|---|---|---|
| on_foot | 91978 | 705 | 0.77 | 30 |
| wingsuit | 3663 | 58 | 1.58 | 8 |
| vehicle | 3506 | 3 | 0.09 | 1 |
| parachute | 2425 | 10 | 0.41 | 2 |
| falling | 2243 | 40 | 1.78 | 4 |

## By rule state

The rule state at each episode's worst sample.

| Rule state | Episodes | Clip | Obscure | Both | Seconds |
|---|---|---|---|---|---|
| S_GRAPPLE_REEL_IN | 7 | 0 | 4 | 3 | 2.53 |
| S_FLAILING_RAGDOLL | 5 | 1 | 0 | 4 | 2.91 |
| S_CRASH_LAND_RAGDOLL | 5 | 1 | 1 | 3 | 0.37 |
| S_JC_REEL_IN_TO_FALLING_HIGH | 4 | 0 | 0 | 4 | 1.99 |
| S_JC_WINGSUIT_OPEN_FROM_FALL | 4 | 0 | 1 | 3 | 0.15 |
| S_IDLE | 4 | 0 | 0 | 4 | 0.11 |
| S_DYING | 2 | 0 | 1 | 1 | 2.74 |
| S_FULL_RAGDOLL | 2 | 0 | 0 | 2 | 1.49 |
| S_RUN_START_0 | 2 | 1 | 0 | 1 | 1.24 |
| S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL | 2 | 0 | 1 | 1 | 0.76 |
| S_RAGDOLL_COVERING | 2 | 0 | 1 | 1 | 0.61 |
| S_EXIT_VEHICLE_PARA_DETACHED | 2 | 0 | 1 | 1 | 0.11 |
| S_GETUP_BLENDIN | 1 | 0 | 1 | 0 | 0.29 |
| S_GRAPPLE_PRE_ATTACH | 1 | 0 | 0 | 1 | 0.13 |
| S_GRAPPLE_REEL_TO_STUNT_LAND | 1 | 0 | 1 | 0 | 0.08 |
| S_EXIT_VEHICLE_PARA | 1 | 0 | 1 | 0 | 0.05 |

## Episodes, the most severe first

Times are seconds on the recording's clock (Rerun's `t`). The video column is the stream frame the video shows at the worst sample, as `locate.py` finds it, with its time in the video. Pitches are degrees at the worst sample: the body's is positive face down, the camera's positive up; "cam over body" is the camera's pitch from the chest's facing (zero when it looks where the chest faces), and "cam over head" the camera's less the drawn head's.

| # | Start t | End t | Seconds | Kind | Severity | Worst t | Video s (frame) | Least clearance m | Segment | Peak obscured | By | Body pitch | Camera pitch | Cam over body | Cam over head | Mode | Traversal | Follow | Rule state | Case |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 330.69 | 333.39 | 2.70 | both | 7.23 | 332.39 | 339.120 (25434) | -0.069 | abdomen | 100% | torso | +144 | -14 | +130 | +16 | on_foot | - | holding | S_DYING | dead |
| 2 | 876.26 | 878.22 | 1.96 | both | 6.16 | 878.18 | 884.907 (66368) | -0.072 | chest | 100% | torso | +139 | -46 | +92 | -109 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 3 | 881.50 | 882.85 | 1.35 | both | 5.11 | 882.72 | 889.440 (66708) | -0.083 | chest | 100% | torso | +144 | -38 | +105 | -77 | on_foot | - | holding | S_FULL_RAGDOLL | ragdoll |
| 4 | 200.15 | 201.37 | 1.23 | both | 4.87 | 201.35 | 208.067 (15605) | -0.077 | lower chest | 100% | torso | +46 | -29 | +16 | -22 | on_foot | - | following | S_RUN_START_0 | on foot |
| 5 | 180.53 | 181.49 | 0.96 | both | 4.31 | 181.49 | 188.213 (14116) | -0.098 | chest | 100% | torso | -7 | -22 | -28 | +37 | falling | - | riding | S_JC_REEL_IN_TO_FALLING_HIGH | a fall past the jump's grace |
| 6 | 156.39 | 157.21 | 0.83 | both | 4.00 | 157.01 | 163.747 (12281) | -0.080 | chest | 100% | torso | +126 | +3 | +129 | -21 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 7 | 77.82 | 78.64 | 0.83 | both | 4.00 | 78.11 | 84.840 (6363) | -0.057 | left shoulder | 100% | torso | +6 | -29 | -23 | +22 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 8 | 89.75 | 90.51 | 0.76 | both | 3.83 | 90.51 | 97.240 (7293) | -0.092 | chest | 100% | torso | -10 | -14 | -24 | +30 | falling | - | riding | S_JC_REEL_IN_TO_FALLING_HIGH | a fall past the jump's grace |
| 9 | 879.77 | 880.33 | 0.56 | both | 3.29 | 879.85 | 886.573 (66493) | -0.047 | chest | 100% | torso | +179 | +15 | -165 | +20 | wingsuit | - | riding | S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL | wingsuit |
| 10 | 878.65 | 879.15 | 0.51 | both | 3.13 | 879.12 | 885.840 (66438) | -0.041 | right shoulder | 100% | torso | +127 | -44 | +84 | -107 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 11 | 155.16 | 155.51 | 0.35 | obscure | 2.51 | 155.32 | 162.067 (12155) | +0.009 | collar | 97% | torso | -35 | +43 | +8 | +120 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 12 | 927.14 | 927.46 | 0.32 | obscure | 2.48 | 927.39 | 934.120 (70059) | +0.003 | left shoulder | 100% | torso | +57 | -39 | +18 | -38 | on_foot | - | holding | S_RAGDOLL_COVERING | ragdoll |
| 13 | 883.26 | 883.56 | 0.29 | obscure | 2.39 | 883.35 | 890.080 (66756) | +0.000 | collar | 100% | torso | +123 | -40 | +84 | -104 | on_foot | - | holding | S_GETUP_BLENDIN | getting up |
| 14 | 61.08 | 61.37 | 0.29 | both | 2.39 | 61.37 | 68.107 (5108) | -0.107 | chest | 100% | torso | +104 | -28 | +77 | -20 | on_foot | - | holding | S_RAGDOLL_COVERING | ragdoll |
| 15 | 292.33 | 292.52 | 0.19 | both | 1.90 | 292.45 | 299.173 (22438) | -0.063 | lower chest | 100% | torso | +91 | -11 | +79 | +48 | on_foot | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 16 | 222.00 | 222.14 | 0.15 | both | 1.68 | 222.12 | 228.840 (17163) | -0.050 | chest | 100% | torso | +98 | -33 | +64 | -37 | on_foot | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 17 | 198.43 | 198.57 | 0.15 | both | 1.68 | 198.55 | 205.267 (15395) | -0.067 | chest | 100% | torso | +58 | -28 | +30 | +56 | on_foot | - | holding | S_FULL_RAGDOLL | ragdoll |
| 18 | 159.56 | 159.69 | 0.13 | both | 1.61 | 159.64 | 166.373 (12478) | -0.015 | collar | 100% | torso | -13 | -23 | -35 | -1 | on_foot | reeling_in | riding | S_GRAPPLE_PRE_ATTACH | grapple or stunt traversal |
| 19 | 815.00 | 815.32 | 0.32 | both | 1.48 | 815.24 | 821.960 (61647) | -0.001 | chest | 56% | torso | -56 | +23 | -33 | +62 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 20 | 874.46 | 874.65 | 0.19 | both | 1.44 | 874.49 | 881.213 (66091) | -0.039 | left upper arm | 73% | torso | +48 | -12 | +35 | +68 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 21 | 700.22 | 700.32 | 0.10 | both | 1.22 | 700.28 | 707.000 (53025) | -0.008 | left foot | 89% | legs | -13 | -47 | -60 | -6 | parachute | - | stepping | S_EXIT_VEHICLE_PARA_DETACHED | parachute |
| 22 | 924.15 | 924.33 | 0.17 | both | 1.09 | 924.29 | 931.013 (69826) | -0.029 | chest | 56% | back | +67 | -13 | +54 | +58 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 23 | 84.12 | 84.34 | 0.21 | both | 1.03 | 84.32 | 91.053 (6829) | -0.002 | chest | 46% | torso | +5 | -27 | -22 | +45 | falling | - | riding | S_JC_REEL_IN_TO_FALLING_HIGH | a fall past the jump's grace |
| 24 | 62.92 | 62.98 | 0.05 | both | 1.02 | 62.98 | 69.707 (5228) | -0.067 | chest | 100% | torso | +14 | -40 | -26 | -39 | on_foot | - | following | S_IDLE | on foot |
| 25 | 1216.79 | 1216.87 | 0.08 | obscure | 0.81 | 1216.85 | 1223.587 (91769) | +0.026 | collar | 62% | torso | +51 | -15 | +36 | +33 | on_foot | - | riding | S_GRAPPLE_REEL_TO_STUNT_LAND | standing on a vehicle |
| 26 | 883.86 | 883.89 | 0.03 | both | 0.69 | 883.86 | 890.587 (66794) | -0.050 | chest | 97% | torso | +34 | -39 | -5 | -35 | on_foot | - | following | S_IDLE | on foot |
| 27 | 291.46 | 291.49 | 0.03 | both | 0.58 | 291.49 | 298.213 (22366) | -0.038 | chest | 78% | torso | +86 | -40 | +46 | -7 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 28 | 12.87 | 12.87 | 0.00 | both | 0.57 | 12.87 | 19.600 (1470) | -0.030 | chest | 100% | torso | +9 | -71 | -62 | +7 | on_foot | - | following | S_IDLE | on foot |
| 29 | 197.89 | 197.91 | 0.01 | both | 0.57 | 197.91 | 204.627 (15347) | -0.118 | chest | 100% | torso | +139 | -68 | +71 | -39 | wingsuit | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 30 | 922.01 | 922.09 | 0.08 | obscure | 0.55 | 922.06 | 928.787 (69659) | +0.006 | collar | 38% | torso | +65 | -27 | +38 | +36 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 31 | 880.86 | 881.06 | 0.20 | obscure | 0.55 | 880.95 | 887.680 (66576) | +0.075 | chest | 21% | torso | +149 | -2 | +147 | -44 | wingsuit | - | riding | S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL | wingsuit |
| 32 | 926.47 | 926.55 | 0.08 | clip | 0.45 | 926.50 | 933.227 (69992) | -0.030 | left upper arm | 0% | - | +51 | -41 | +10 | -34 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 33 | 910.61 | 910.73 | 0.12 | obscure | 0.40 | 910.73 | 917.453 (68809) | +0.048 | chest | 19% | torso | -34 | -2 | -36 | -59 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 34 | 934.17 | 934.19 | 0.03 | obscure | 0.40 | 934.17 | 940.893 (70567) | +0.039 | chest | 51% | back | +115 | -77 | +38 | -56 | on_foot | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 35 | 221.02 | 221.05 | 0.03 | both | 0.32 | 221.05 | 227.773 (17083) | -0.024 | chest | 40% | torso | +86 | -42 | +43 | -8 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 36 | 156.00 | 156.08 | 0.08 | obscure | 0.31 | 156.05 | 162.787 (12209) | +0.101 | chest | 17% | torso | +8 | +28 | +36 | +82 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 37 | 699.60 | 699.61 | 0.01 | obscure | 0.31 | 699.61 | 706.347 (52976) | +0.024 | chest | 49% | back | +98 | -18 | +80 | -53 | parachute | - | stepping | S_EXIT_VEHICLE_PARA_DETACHED | parachute |
| 38 | 815.80 | 815.85 | 0.05 | both | 0.30 | 815.85 | 822.573 (61693) | -0.011 | collar | 22% | torso | -25 | +9 | -15 | +31 | falling | - | riding | S_JC_REEL_IN_TO_FALLING_HIGH | a fall past the jump's grace |
| 39 | 347.12 | 347.14 | 0.03 | both | 0.25 | 347.14 | 353.867 (26540) | -0.019 | collar | 29% | torso | -3 | +43 | +40 | +12 | on_foot | - | riding | S_IDLE | climbing with the hands |
| 40 | 699.03 | 699.08 | 0.05 | obscure | 0.24 | 699.08 | 705.813 (52936) | +0.048 | chest | 16% | legs | -88 | -11 | -99 | +7 | vehicle | - | stepping | S_EXIT_VEHICLE_PARA | vehicle |
| 41 | 73.83 | 73.84 | 0.01 | obscure | 0.22 | 73.84 | 80.573 (6043) | +0.022 | chest | 33% | torso | -59 | -4 | -63 | -15 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 42 | 1050.46 | 1050.47 | 0.01 | both | 0.21 | 1050.46 | 1057.187 (79289) | -0.031 | chest | 17% | torso | +86 | -42 | +44 | -8 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 43 | 334.69 | 334.72 | 0.04 | obscure | 0.20 | 334.72 | 341.453 (25609) | +0.062 | chest | 16% | torso | +108 | +20 | +127 | +61 | on_foot | - | holding | S_DYING | dead |
| 44 | 923.84 | 923.84 | 0.00 | clip | 0.19 | 923.84 | 930.573 (69793) | -0.023 | collar | 10% | torso | +80 | -2 | +78 | +53 | wingsuit | - | riding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 45 | 293.49 | 293.50 | 0.01 | clip | 0.15 | 293.50 | 300.227 (22517) | -0.009 | chest | 8% | torso | +18 | -0 | +18 | +47 | on_foot | - | following | S_RUN_START_0 | on foot |
