# Body scan of sessions/2026-12-18_03-26-24_490/recordings/2026-12-18_03-26-25_676/tracking.jc3trk

103815 camera samples measured, each the active camera's tick pose against the `Final` pose pass of the same tick; skipped 1 without a camera, 101 in the loading view, 1695 in UI mode, 459 without a recent pose pass, and 0 whose pass holds no torso (a drawn body stretched past the recording's range). 2515 flagged (2.42%), in 95 episodes: 27 with a clip, 36 obscuring, 36 detached, and 61 through the head (an episode can hold several).

A sample clips when the eye's clearance from the torso, a leg, or an upper arm is under +0.000 m (negative inside) and at least 5% of a 9 by 7 ray grid across the central 70 by 50 degrees of the view looks through the body's inside (a ray that starts inside, or enters within the 0.02 m near plane, and goes on through 0.05 m or more of it). It is obscured when at least 15% of the grid first meets the torso or a leg within 1.00 m and sees its inside, points no more than 15 degrees below the horizon, meets it within 0.10 m of the eye, or meets the torso's back (a surface facing within 45 degrees of straight back): looking down at one's own chest and legs does none of these. The eye in the neck ignores the capsules that reach into it. It is detached when the eye is 0.50 m or more from the drawn head's eyes (the point 0.120 m up, 0.065 m forward, and 0.000 m across the head bone). It looks through the head when the eye sits at the collar, within 0.18 m of the upper torso's joints, and the camera faces 50 degrees or more away from the drawn head. Flagged samples up to 0.30 s apart are one episode.

## By mode

| Mode | Samples | Flagged | Flagged % | Episodes |
|---|---|---|---|---|
| on_foot | 91978 | 1816 | 1.97 | 61 |
| wingsuit | 3663 | 201 | 5.49 | 14 |
| vehicle | 3506 | 71 | 2.03 | 1 |
| parachute | 2425 | 316 | 13.03 | 13 |
| falling | 2243 | 111 | 4.95 | 6 |

## By rule state

The rule state at each episode's worst sample, and how many of its episodes hold each signal.

| Rule state | Episodes | Clip | Obscure | Detached | Through head | Seconds |
|---|---|---|---|---|---|---|
| S_GRAPPLE_REEL_IN | 17 | 4 | 8 | 9 | 9 | 7.61 |
| S_JC_PARACHUTE_IDLE | 10 | 0 | 0 | 4 | 7 | 2.64 |
| S_JC_WINGSUIT_OPEN_FROM_FALL | 10 | 3 | 4 | 0 | 10 | 1.20 |
| S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | 7 | 0 | 0 | 7 | 0 | 3.13 |
| S_CRASH_LAND_RAGDOLL | 5 | 3 | 4 | 3 | 3 | 1.15 |
| S_JC_REEL_IN_TO_FALLING_HIGH | 4 | 3 | 3 | 0 | 4 | 2.39 |
| S_RAGDOLL_COVERING | 4 | 1 | 2 | 1 | 3 | 1.68 |
| S_IDLE | 4 | 3 | 3 | 1 | 1 | 1.63 |
| S_FLAILING_RAGDOLL | 3 | 3 | 2 | 0 | 2 | 0.87 |
| S_GETUP_POSEMATCHING | 3 | 1 | 1 | 2 | 1 | 0.84 |
| S_LAND_IDLE_0 | 3 | 0 | 0 | 0 | 3 | 0.04 |
| S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL | 2 | 1 | 2 | 1 | 1 | 4.40 |
| S_DYING | 2 | 1 | 2 | 1 | 1 | 3.08 |
| S_FULL_RAGDOLL | 2 | 2 | 2 | 1 | 2 | 2.60 |
| S_EXIT_VEHICLE_PARA_DETACHED | 2 | 1 | 2 | 1 | 1 | 1.16 |
| S_GETUP_BLENDIN | 2 | 0 | 0 | 0 | 2 | 0.72 |
| S_RUN_START_0 | 2 | 1 | 0 | 1 | 1 | 0.11 |
| S_JC_PARACHUTE_OPEN_FROM_WINGSUIT | 1 | 0 | 0 | 1 | 0 | 1.05 |
| S_GRAPPLE_REEL_TO_STUNT_LAND | 1 | 0 | 1 | 1 | 1 | 0.61 |
| S_ENTER_PASSENGER_NO_DOOR_VEHICLE | 1 | 0 | 0 | 0 | 1 | 0.45 |
| S_JC_WINGSUIT_IDLE | 1 | 0 | 0 | 0 | 1 | 0.41 |
| S_JC_HITREACT_STUMBLE_IDLE_BACKWARD | 1 | 0 | 0 | 0 | 1 | 0.35 |
| S_FLICK_0 | 1 | 0 | 0 | 1 | 0 | 0.35 |
| S_IN_AIR_GRPL_FIRE_120R | 1 | 0 | 0 | 0 | 1 | 0.32 |
| S_GETUP | 1 | 0 | 0 | 0 | 1 | 0.24 |
| S_GRAPPLE_PRE_ATTACH | 1 | 0 | 0 | 1 | 0 | 0.23 |
| S_GRAPPLE_JUMP_UP | 1 | 0 | 0 | 0 | 1 | 0.12 |
| S_IN_AIR_PRE_REEL | 1 | 0 | 0 | 0 | 1 | 0.09 |
| S_JC_PARACHUTE_TO_FALL | 1 | 0 | 0 | 0 | 1 | 0.03 |
| S_FAST_FALLING | 1 | 0 | 0 | 0 | 1 | 0.03 |

## Episodes, the most severe first

Times are seconds on the recording's clock (Rerun's `t`). The video column is the stream frame the video shows at the worst sample, as `locate.py` finds it, with its time in the video. Pitches are degrees at the worst sample: the body's is positive face down, the camera's positive up; "cam over body" is the camera's pitch from the chest's facing (zero when it looks where the chest faces), and "cam over head" the camera's less the drawn head's. "Head eye" is the eye's distance from the drawn head's eyes at the worst sample, and "Head angle" the angle of the camera's facing from the drawn head's, both over the whole episode's peak where the signal flagged it.

| # | Start t | End t | Seconds | Kind | Severity | Worst t | Video s (frame) | Least clearance m | Segment | Peak obscured | By | Peak head eye m | Peak head angle | Body pitch | Camera pitch | Cam over body | Cam over head | Mode | Traversal | Follow | Rule state | Case |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 881.46 | 883.92 | 2.45 | clip+obscure+detached+head | 21.82 | 882.85 | 889.573 (66718) | -0.083 | chest | 100% | torso | 0.60 | 179 | +120 | -39 | +82 | -79 | on_foot | - | holding | S_FULL_RAGDOLL | ragdoll |
| 2 | 876.13 | 880.33 | 4.20 | clip+obscure+detached+head | 21.73 | 879.79 | 886.520 (66489) | -0.072 | chest | 100% | - | 0.66 | 146 | +151 | +6 | +157 | +0 | wingsuit | - | riding | S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL | wingsuit |
| 3 | 88.92 | 90.51 | 1.59 | clip+obscure+head | 13.61 | 89.80 | 96.533 (7240) | -0.092 | chest | 100% | torso | 0.19 | 148 | -116 | +11 | -106 | -7 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 4 | 814.84 | 815.85 | 1.02 | clip+obscure+detached+head | 12.54 | 814.93 | 821.653 (61624) | -0.011 | collar | 56% | torso | 0.51 | 164 | -54 | +14 | -40 | +12 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 5 | 156.39 | 157.37 | 0.99 | clip+obscure+head | 11.67 | 157.21 | 163.947 (12296) | -0.080 | chest | 100% | torso | 0.28 | 157 | -149 | +0 | -149 | -17 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple or stunt traversal |
| 6 | 60.81 | 61.84 | 1.03 | clip+obscure+detached+head | 11.59 | 61.67 | 68.400 (5130) | -0.107 | chest | 100% | - | 0.67 | 154 | +63 | -21 | +41 | -18 | on_foot | - | holding | S_RAGDOLL_COVERING | ragdoll |
| 7 | 77.82 | 78.64 | 0.83 | clip+obscure+head | 10.46 | 78.35 | 85.080 (6381) | -0.057 | left shoulder | 100% | torso | 0.44 | 155 | -41 | -28 | -70 | -43 | on_foot | reeling_in | riding | S_JC_REEL_IN_TO_FALLING_HIGH | grapple or stunt traversal |
| 8 | 62.26 | 62.98 | 0.72 | clip+obscure+head | 9.24 | 62.26 | 68.987 (5174) | -0.067 | chest | 100% | - | 0.26 | 149 | -39 | -15 | -54 | -60 | on_foot | - | holding | S_GETUP_POSEMATCHING | ragdoll |
| 9 | 221.87 | 222.48 | 0.61 | clip+obscure+detached+head | 8.80 | 222.18 | 228.907 (17168) | -0.050 | chest | 100% | - | 0.71 | 153 | +97 | -33 | +64 | -41 | on_foot | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 10 | 159.52 | 160.04 | 0.52 | clip+obscure+head | 8.43 | 159.52 | 166.280 (12471) | -0.015 | collar | 100% | - | 0.15 | 157 | +3 | -13 | -9 | -4 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple or stunt traversal |
| 11 | 155.16 | 155.55 | 0.39 | obscure+head | 7.73 | 155.23 | 161.960 (12147) | +0.009 | collar | 97% | torso | 0.12 | 164 | -21 | +42 | +21 | +84 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 12 | 330.36 | 333.39 | 3.04 | clip+obscure+detached+head | 7.67 | 332.39 | 339.120 (25434) | -0.069 | abdomen | 100% | torso | 0.73 | 56 | +144 | -14 | +130 | +16 | on_foot | - | holding | S_DYING | dead |
| 13 | 699.03 | 699.61 | 0.59 | obscure+head | 7.15 | 699.61 | 706.347 (52976) | +0.016 | left upper arm | 49% | back | 0.26 | 133 | +98 | -18 | +80 | -53 | parachute | - | stepping | S_EXIT_VEHICLE_PARA_DETACHED | parachute |
| 14 | 280.62 | 280.92 | 0.29 | head | 6.11 | 280.82 | 287.547 (21566) | +0.096 | right clavicle | 0% | - | 0.30 | 153 | -11 | -23 | -34 | -42 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 15 | 942.25 | 942.93 | 0.68 | head | 6.03 | 942.25 | 948.973 (71173) | +0.005 | right shoulder | 0% | - | 0.29 | 113 | +151 | -24 | +127 | +3 | on_foot | - | holding | S_GETUP_BLENDIN | getting up |
| 16 | 644.13 | 644.48 | 0.35 | head | 5.13 | 644.14 | 650.867 (48815) | +0.030 | collar | 0% | - | 0.24 | 127 | +43 | -21 | +22 | +10 | on_foot | - | riding | S_JC_HITREACT_STUMBLE_IDLE_BACKWARD | hit reaction |
| 17 | 200.15 | 201.37 | 1.23 | clip+obscure+head | 5.11 | 201.11 | 207.840 (15588) | -0.077 | lower chest | 100% | torso | 0.34 | 86 | +75 | -30 | +45 | -84 | on_foot | - | following | S_IDLE | a fall past the jump's grace |
| 18 | 911.23 | 911.49 | 0.25 | head | 5.03 | 911.26 | 917.987 (68849) | -0.012 | right shoulder | 2% | - | 0.27 | 140 | -39 | -8 | -48 | -55 | on_foot | - | riding | S_JC_REEL_IN_TO_FALLING_HIGH | a fall past the jump's grace |
| 19 | 292.23 | 292.72 | 0.48 | clip+obscure+detached+head | 5.03 | 292.58 | 299.307 (22448) | -0.063 | lower chest | 100% | - | 0.53 | 112 | +92 | -11 | +82 | +46 | on_foot | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 20 | 222.94 | 223.18 | 0.24 | head | 4.72 | 223.06 | 229.787 (17234) | +0.060 | collar | 0% | - | 0.30 | 136 | +159 | -14 | +145 | +14 | on_foot | - | holding | S_GETUP | getting up |
| 21 | 180.53 | 181.54 | 1.02 | clip+obscure+head | 4.44 | 181.49 | 188.213 (14116) | -0.098 | chest | 100% | torso | 0.27 | 74 | -7 | -22 | -28 | +37 | falling | - | riding | S_JC_REEL_IN_TO_FALLING_HIGH | a fall past the jump's grace |
| 22 | 1216.25 | 1216.87 | 0.61 | obscure+detached+head | 4.35 | 1216.75 | 1223.480 (91761) | +0.026 | collar | 62% | torso | 0.76 | 96 | +12 | -15 | -3 | +25 | on_foot | - | riding | S_GRAPPLE_REEL_TO_STUNT_LAND | standing on a vehicle |
| 23 | 1071.83 | 1072.88 | 1.05 | detached | 4.07 | 1072.15 | 1078.880 (80916) | +0.084 | right clavicle | 2% | - | 1.24 | - | -27 | -19 | -46 | -7 | parachute | - | riding | S_JC_PARACHUTE_OPEN_FROM_WINGSUIT | parachute |
| 24 | 1079.89 | 1080.05 | 0.16 | head | 4.02 | 1079.91 | 1086.640 (81498) | +0.079 | left clavicle | 0% | - | 0.34 | 141 | -1 | +55 | +53 | +87 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 25 | 158.49 | 158.81 | 0.32 | head | 4.01 | 158.79 | 165.520 (12414) | +0.076 | collar | 0% | - | 0.15 | 111 | +1 | -13 | -12 | -25 | on_foot | - | riding | S_IN_AIR_GRPL_FIRE_120R | a fall past the jump's grace |
| 26 | 670.00 | 670.45 | 0.45 | head | 3.76 | 670.15 | 676.880 (50766) | +0.051 | collar | 0% | - | 0.12 | 96 | +40 | -32 | +8 | -8 | vehicle | - | stepping | S_ENTER_PASSENGER_NO_DOOR_VEHICLE | vehicle |
| 27 | 923.72 | 924.33 | 0.61 | clip+obscure+head | 3.57 | 924.15 | 930.880 (69816) | -0.029 | chest | 56% | torso | 0.28 | 86 | +68 | -11 | +56 | +65 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 28 | 84.11 | 84.40 | 0.29 | clip+obscure+head | 3.23 | 84.11 | 90.840 (6813) | -0.002 | chest | 46% | - | 0.29 | 100 | +24 | -23 | +2 | +35 | on_foot | reeling_in | riding | S_JC_REEL_IN_TO_FALLING_HIGH | grapple or stunt traversal |
| 29 | 699.97 | 700.54 | 0.57 | clip+obscure+detached | 2.99 | 700.28 | 707.000 (53025) | -0.008 | left foot | 89% | legs | 0.63 | - | -13 | -47 | -60 | -6 | parachute | - | stepping | S_EXIT_VEHICLE_PARA_DETACHED | parachute |
| 30 | 291.30 | 291.49 | 0.19 | clip+obscure+head | 2.93 | 291.49 | 298.213 (22366) | -0.038 | chest | 78% | torso | 0.25 | 108 | +86 | -40 | +46 | -7 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 31 | 921.90 | 922.09 | 0.19 | obscure+head | 2.81 | 922.07 | 928.800 (69660) | +0.006 | collar | 38% | torso | 0.28 | 105 | +85 | -27 | +58 | +20 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 32 | 199.52 | 199.84 | 0.32 | head | 2.59 | 199.52 | 206.267 (15470) | +0.003 | collar | 5% | - | 0.22 | 86 | +53 | -33 | +20 | +11 | on_foot | - | holding | S_RAGDOLL_COVERING | ragdoll |
| 33 | 183.13 | 183.32 | 0.19 | head | 2.53 | 183.32 | 190.040 (14253) | -0.024 | chest | 0% | - | 0.19 | 99 | +89 | -57 | +32 | -42 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 34 | 1088.19 | 1088.31 | 0.12 | head | 2.52 | 1088.30 | 1095.027 (82127) | +0.084 | left clavicle | 0% | - | 0.45 | 113 | -9 | -18 | -27 | +30 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 35 | 927.14 | 927.46 | 0.32 | obscure | 2.48 | 927.39 | 934.120 (70059) | +0.003 | left shoulder | 100% | torso | 0.14 | - | +57 | -39 | +18 | -38 | on_foot | - | holding | S_RAGDOLL_COVERING | ragdoll |
| 36 | 73.83 | 74.78 | 0.95 | obscure+detached | 2.34 | 74.63 | 81.360 (6102) | +0.022 | chest | 33% | - | 0.85 | - | -3 | -30 | -34 | +23 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 37 | 1078.32 | 1079.47 | 1.15 | detached | 2.30 | 1078.70 | 1085.427 (81407) | +0.138 | left clavicle | 0% | - | 0.79 | - | +9 | +35 | +43 | +46 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 38 | 1050.35 | 1050.47 | 0.12 | clip+obscure+head | 2.22 | 1050.46 | 1057.187 (79289) | -0.031 | chest | 17% | torso | 0.22 | 104 | +86 | -42 | +44 | -8 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 39 | 870.46 | 870.58 | 0.12 | head | 2.22 | 870.58 | 877.307 (65798) | -0.018 | chest | 11% | torso | 0.22 | 104 | +86 | -34 | +52 | +8 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 40 | 220.93 | 221.05 | 0.12 | clip+obscure+head | 2.21 | 221.02 | 227.747 (17081) | -0.024 | chest | 40% | torso | 0.26 | 104 | +86 | -42 | +43 | -8 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 41 | 895.43 | 895.89 | 0.45 | detached | 1.96 | 895.73 | 902.453 (67684) | +0.257 | right clavicle | 0% | - | 0.98 | - | -2 | -10 | -12 | +16 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 42 | 273.82 | 273.92 | 0.09 | head | 1.91 | 273.89 | 280.613 (21046) | -0.001 | collar | 0% | - | 0.11 | 102 | +88 | -55 | +33 | -35 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 43 | 939.43 | 939.52 | 0.09 | head | 1.89 | 939.52 | 946.253 (70969) | +0.003 | collar | 0% | - | 0.13 | 101 | +88 | -50 | +38 | -26 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 44 | 1077.70 | 1077.84 | 0.14 | detached+head | 1.83 | 1077.83 | 1084.560 (81342) | +0.068 | right clavicle | 0% | - | 0.56 | 88 | +1 | -14 | -13 | -62 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 45 | 933.14 | 933.22 | 0.08 | head | 1.78 | 933.20 | 939.933 (70495) | +0.026 | collar | 0% | - | 0.11 | 103 | +88 | -53 | +36 | -30 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 46 | 56.92 | 57.57 | 0.65 | detached+head | 1.72 | 57.52 | 64.253 (4819) | +0.024 | collar | 0% | - | 0.78 | 60 | -10 | -20 | -29 | +35 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 47 | 1187.11 | 1187.66 | 0.54 | detached | 1.70 | 1187.35 | 1194.093 (89557) | +0.273 | left clavicle | 0% | - | 0.83 | - | +4 | -10 | -5 | +23 | on_foot | - | following | S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | on foot |
| 48 | 910.61 | 910.86 | 0.25 | obscure+head | 1.70 | 910.86 | 917.587 (68819) | +0.048 | chest | 19% | - | 0.22 | 74 | +120 | -2 | +117 | -74 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 49 | 198.43 | 198.57 | 0.15 | clip+obscure+head | 1.68 | 198.55 | 205.267 (15395) | -0.067 | chest | 100% | torso | 0.31 | 78 | +58 | -28 | +30 | +56 | on_foot | - | holding | S_FULL_RAGDOLL | ragdoll |
| 50 | 1423.58 | 1424.03 | 0.45 | detached | 1.66 | 1423.66 | 1430.387 (107279) | +0.213 | right clavicle | 0% | - | 0.87 | - | -1 | -10 | -11 | +24 | on_foot | - | following | S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | on foot |
| 51 | 975.30 | 975.75 | 0.45 | detached | 1.62 | 975.42 | 982.147 (73661) | +0.215 | right clavicle | 0% | - | 0.85 | - | -1 | -18 | -19 | +24 | on_foot | - | following | S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | on foot |
| 52 | 27.75 | 28.20 | 0.45 | detached | 1.61 | 27.82 | 34.547 (2591) | +0.160 | right clavicle | 0% | - | 0.85 | - | -2 | -38 | -41 | +23 | on_foot | - | following | S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | on foot |
| 53 | 874.46 | 874.65 | 0.19 | clip+obscure+head | 1.60 | 874.46 | 881.187 (66089) | -0.039 | left upper arm | 73% | torso | 0.28 | 77 | +48 | -11 | +37 | +69 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 54 | 1099.23 | 1099.68 | 0.45 | detached | 1.54 | 1099.32 | 1106.053 (82954) | +0.216 | right clavicle | 0% | - | 0.82 | - | +3 | -12 | -9 | +21 | on_foot | - | following | S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | on foot |
| 55 | 54.22 | 54.64 | 0.43 | detached | 1.47 | 54.39 | 61.120 (4584) | +0.243 | right clavicle | 0% | - | 0.81 | - | +3 | -13 | -10 | +17 | on_foot | - | following | S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | on foot |
| 56 | 809.90 | 810.18 | 0.28 | detached | 1.34 | 810.09 | 816.813 (61261) | +0.305 | right clavicle | 0% | - | 0.89 | - | -1 | -9 | -10 | +56 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 57 | 70.09 | 70.44 | 0.35 | detached | 1.31 | 70.20 | 76.933 (5770) | +0.265 | right clavicle | 0% | - | 0.80 | - | +3 | -24 | -21 | +16 | on_foot | - | following | S_GRAPPLE_REEL_TO_LAND_SLIDE_0 | on foot |
| 58 | 192.05 | 192.47 | 0.41 | head | 1.10 | 192.47 | 199.187 (14939) | +0.040 | collar | 0% | - | 0.11 | 57 | +39 | +4 | +42 | +53 | wingsuit | - | riding | S_JC_WINGSUIT_IDLE | wingsuit |
| 59 | 1121.92 | 1122.15 | 0.23 | detached | 1.04 | 1122.06 | 1128.787 (84659) | +0.178 | left clavicle | 0% | - | 0.79 | - | -16 | -48 | -64 | +23 | on_foot | - | riding | S_GRAPPLE_PRE_ATTACH | jump |
| 60 | 291.80 | 291.81 | 0.01 | head | 0.85 | 291.81 | 298.533 (22390) | +0.057 | collar | 0% | - | 0.08 | 106 | +140 | -52 | +88 | -31 | wingsuit | - | riding | S_JC_WINGSUIT_OPEN_FROM_FALL | wingsuit |
| 61 | 289.42 | 289.88 | 0.45 | detached | 0.83 | 289.62 | 296.347 (22226) | +0.160 | right clavicle | 0% | - | 0.56 | - | -51 | -42 | -93 | -14 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 62 | 928.81 | 928.82 | 0.01 | head | 0.82 | 928.81 | 935.533 (70165) | +0.034 | chest | 0% | - | 0.22 | 104 | -137 | -40 | -178 | -37 | on_foot | - | holding | S_RAGDOLL_COVERING | ragdoll |
| 63 | 1188.23 | 1188.39 | 0.16 | detached | 0.82 | 1188.29 | 1195.027 (89627) | +0.585 | collar | 0% | - | 0.76 | - | -5 | -4 | -9 | +30 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 64 | 295.42 | 295.54 | 0.12 | detached | 0.79 | 295.49 | 302.213 (22666) | +0.524 | left upper arm | 0% | - | 0.82 | - | -6 | -1 | -7 | +15 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple or stunt traversal |
| 65 | 283.22 | 283.28 | 0.05 | head | 0.75 | 283.22 | 289.947 (21746) | +0.096 | right clavicle | 0% | - | 0.15 | 73 | -2 | -14 | -16 | +44 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 66 | 300.53 | 300.90 | 0.37 | detached | 0.71 | 300.74 | 307.467 (23060) | +0.067 | left clavicle | 0% | - | 0.54 | - | +46 | -68 | -22 | +9 | on_foot | - | riding | S_IDLE | standing on a vehicle |
| 67 | 303.93 | 304.28 | 0.35 | detached | 0.64 | 304.18 | 310.907 (23318) | +0.090 | right clavicle | 0% | - | 0.52 | - | +55 | -68 | -13 | +16 | on_foot | - | riding | S_FLICK_0 | standing on a vehicle |
| 68 | 1087.26 | 1087.42 | 0.16 | head | 0.63 | 1087.39 | 1094.120 (82059) | +0.052 | left clavicle | 0% | - | 0.31 | 56 | -1 | -18 | -20 | -23 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 69 | 1092.46 | 1092.55 | 0.09 | head | 0.62 | 1092.55 | 1099.280 (82446) | +0.063 | collar | 0% | - | 0.06 | 60 | +27 | -25 | +2 | +26 | on_foot | pre_reel | riding | S_IN_AIR_PRE_REEL | grapple or stunt traversal |
| 70 | 1124.50 | 1124.62 | 0.12 | head | 0.60 | 1124.62 | 1131.347 (84851) | +0.103 | right clavicle | 0% | - | 0.12 | 57 | +1 | -62 | -60 | -1 | on_foot | - | riding | S_GRAPPLE_JUMP_UP | a fall past the jump's grace |
| 71 | 934.57 | 934.66 | 0.10 | detached | 0.59 | 934.57 | 941.293 (70597) | +0.485 | collar | 0% | - | 0.72 | - | +117 | -31 | +86 | -2 | on_foot | - | holding | S_GETUP_POSEMATCHING | ragdoll |
| 72 | 930.21 | 930.25 | 0.04 | head | 0.57 | 930.25 | 936.973 (70273) | +0.032 | right shoulder | 0% | - | 0.10 | 69 | +47 | -52 | -4 | -38 | on_foot | - | holding | S_GETUP_BLENDIN | getting up |
| 73 | 12.87 | 12.87 | 0.00 | clip+obscure | 0.57 | 12.87 | 19.600 (1470) | -0.030 | chest | 100% | torso | 0.22 | - | +9 | -71 | -62 | +7 | on_foot | - | following | S_IDLE | on foot |
| 74 | 197.89 | 197.91 | 0.01 | clip+obscure+head | 0.57 | 197.91 | 204.627 (15347) | -0.118 | chest | 100% | torso | 0.17 | 83 | +139 | -68 | +71 | -39 | wingsuit | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 75 | 880.86 | 881.06 | 0.20 | obscure | 0.55 | 880.95 | 887.680 (66576) | +0.075 | chest | 21% | torso | 0.21 | - | +149 | -2 | +147 | -44 | wingsuit | - | riding | S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL | wingsuit |
| 76 | 1186.59 | 1186.68 | 0.09 | detached | 0.45 | 1186.64 | 1193.373 (89503) | +0.526 | collar | 0% | - | 0.63 | - | +3 | -10 | -7 | +41 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 77 | 926.47 | 926.55 | 0.08 | clip | 0.45 | 926.50 | 933.227 (69992) | -0.030 | left upper arm | 0% | - | 0.12 | - | +51 | -41 | +10 | -34 | on_foot | - | holding | S_FLAILING_RAGDOLL | ragdoll |
| 78 | 1090.92 | 1090.95 | 0.03 | head | 0.42 | 1090.92 | 1097.653 (82324) | +0.109 | left clavicle | 0% | - | 0.12 | 66 | +1 | -50 | -49 | +6 | falling | - | riding | S_JC_PARACHUTE_TO_FALL | a fall past the jump's grace |
| 79 | 934.17 | 934.19 | 0.03 | obscure | 0.40 | 934.17 | 940.893 (70567) | +0.039 | chest | 51% | back | 0.28 | - | +115 | -77 | +38 | -56 | on_foot | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 80 | 83.79 | 83.80 | 0.01 | head | 0.35 | 83.79 | 90.520 (6789) | +0.089 | collar | 0% | - | 0.09 | 67 | +40 | -16 | +24 | +56 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 81 | 293.42 | 293.50 | 0.08 | clip+head | 0.33 | 293.45 | 300.173 (22513) | -0.009 | chest | 8% | - | 0.25 | 52 | +22 | -0 | +22 | +48 | on_foot | - | following | S_RUN_START_0 | on foot |
| 82 | 156.00 | 156.08 | 0.08 | obscure | 0.31 | 156.05 | 162.787 (12209) | +0.101 | chest | 17% | torso | 0.12 | - | +8 | +28 | +36 | +82 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple line locked |
| 83 | 32.95 | 33.00 | 0.05 | head | 0.31 | 33.00 | 39.733 (2980) | +0.015 | left upper arm | 0% | - | 0.09 | 53 | +44 | +4 | +48 | -18 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | ground grapple reel |
| 84 | 80.48 | 80.51 | 0.03 | head | 0.29 | 80.51 | 87.240 (6543) | +0.109 | left shoulder | 0% | - | 0.11 | 58 | +7 | -58 | -51 | +6 | falling | - | riding | S_FAST_FALLING | a fall past the jump's grace |
| 85 | 284.33 | 284.38 | 0.05 | head | 0.28 | 284.38 | 291.107 (21833) | +0.089 | collar | 0% | - | 0.08 | 52 | -19 | -10 | -29 | +51 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 86 | 347.12 | 347.14 | 0.03 | clip+obscure | 0.25 | 347.14 | 353.867 (26540) | -0.019 | collar | 29% | torso | 0.04 | - | -3 | +43 | +40 | +12 | on_foot | - | riding | S_IDLE | climbing with the hands |
| 87 | 288.46 | 288.52 | 0.05 | detached | 0.24 | 288.49 | 295.213 (22141) | +0.213 | right clavicle | 0% | - | 0.50 | - | -54 | -33 | -87 | -31 | parachute | - | riding | S_JC_PARACHUTE_IDLE | parachute |
| 88 | 449.55 | 449.58 | 0.03 | head | 0.22 | 449.58 | 456.307 (34223) | +0.108 | left clavicle | 0% | - | 0.09 | 54 | +12 | -65 | -52 | -8 | falling | - | riding | S_LAND_IDLE_0 | jump |
| 89 | 702.00 | 702.01 | 0.01 | head | 0.20 | 702.01 | 708.760 (53157) | +0.086 | collar | 0% | - | 0.09 | 56 | -2 | -45 | -47 | +29 | falling | - | following | S_LAND_IDLE_0 | a fall past the jump's grace |
| 90 | 334.69 | 334.72 | 0.04 | obscure | 0.20 | 334.72 | 341.453 (25609) | +0.062 | chest | 16% | torso | 0.25 | - | +108 | +20 | +127 | +61 | on_foot | - | holding | S_DYING | dead |
| 91 | 941.10 | 941.13 | 0.03 | detached | 0.18 | 941.10 | 947.827 (71087) | +0.503 | collar | 0% | - | 0.52 | - | +116 | -36 | +80 | -73 | on_foot | - | holding | S_GETUP_POSEMATCHING | ragdoll |
| 92 | 930.77 | 930.79 | 0.03 | detached | 0.17 | 930.79 | 937.520 (70314) | +0.346 | right clavicle | 0% | - | 0.51 | - | +27 | -59 | -32 | -12 | on_foot | - | following | S_RUN_START_0 | on foot |
| 93 | 1213.72 | 1213.73 | 0.01 | detached | 0.13 | 1213.73 | 1220.467 (91535) | +0.559 | left upper arm | 0% | - | 0.51 | - | -2 | -3 | -5 | +37 | on_foot | reeling_in | riding | S_GRAPPLE_REEL_IN | grapple or stunt traversal |
| 94 | 940.67 | 940.69 | 0.01 | detached | 0.13 | 940.69 | 947.413 (71056) | +0.453 | chest | 0% | - | 0.51 | - | +133 | -40 | +93 | -87 | on_foot | - | holding | S_CRASH_LAND_RAGDOLL | ragdoll |
| 95 | 91.75 | 91.75 | 0.00 | head | 0.13 | 91.75 | 98.480 (7386) | +0.084 | collar | 0% | - | 0.07 | 50 | +3 | -38 | -35 | +49 | falling | - | following | S_LAND_IDLE_0 | a fall past the jump's grace |
