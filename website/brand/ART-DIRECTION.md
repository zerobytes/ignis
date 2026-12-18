# Art briefs

## Identity board

Create a refined identity for IGNIS, a 3D game engine: the spark of an idea becoming a playable world. A large standalone mark and the same mark beside the word IGNIS on warm charcoal. A sculptural vermilion ember rising into an asymmetrical flame, with a pointed portal cut through the center. Compact, legible silhouette, few curves, architectural uppercase lettering with diagonal terminals. Warm ivory letters. No controllers, esports imagery, circular badge, shadows or glow.

## Standalone mark

Only the flame and portal symbol. Preserve the ascending curved flame, smaller right-hand tip and pointed doorway in negative space. Vermilion fill; transparent background and interior. No wordmark or backdrop.

## Horizontal signature

The same flame/portal at left, ivory IGNIS at right. Match the architectural lettering of the board. Clean solid letter strokes and smooth contours. Dark charcoal background, no supporting copy. The signature is intended for dark surfaces.

## Portal atmosphere

A monumental abstract doorway formed from dark basalt, shaped like an asymmetrical sculpted flame, standing on a volcanic landscape. A narrow molten-orange interior lights the portal and the cracks at its base. Fine eroded, stratified stone; restrained embers and a few hovering obsidian fragments, suggesting a world assembling. Low viewpoint, quiet dramatic composition, physically plausible materials, near-black stone and warm horizon. No people, text, buildings or purple/blue neon. Conceptual brand artwork, explicitly separate from engine screenshots.

## Social profiles

Run `swift website/brand/social.swift` on macOS from the repository root.
It uses the local symbol and Space Grotesk to draw the following PNG files
in `artifacts/marketing/`. Running it again replaces the current artwork.

| File | Canvas | Composition |
| --- | --- | --- |
| `ignis-avatar.png` | 1024 × 1024 | Mark on charcoal with room for circular cropping |
| `linkedin.png` | 1512 × 256 | Company header with space for the logo on the left |
| `x-bluesky.png` | 1500 × 500 | Wide profile header |
| `youtube.png` | 2560 × 1440 | Centered signature within the mobile crop |

The sunrise and pine silhouettes are brand illustrations. Keep them separate
from gameplay captures and renderer demonstrations.

## First Light

Run `swift -O website/brand/score.swift` on macOS from the repository root.
The script synthesizes the entire cue, including the wind texture and bell
motif, and writes `artifacts/marketing/first-light.wav` (16 s, stereo, 48 kHz,
24-bit PCM). The swell leads into the downbeat at 8 s. The opening notes
return at 13 s for the wordmark. Keep the score separate from native game
audio when describing a capture. Adjust the final mix against the footage.
