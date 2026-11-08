# Adaptive humanoid locomotion — EAF-238

The starting character is the existing MakeHuman-derived Ignis human used by
Land of Survivors. Its current walk/run is artistically rejected. Contact
correction alone must not be presented as an accepted natural walk.

## Delivery plan

1. **Current increment: physical supports.** Connect the existing native clip
   evaluator and two-segment IK to fixed physical colliders in offline local
   sessions. Validate sole footprint, hold world-space stance anchors, adapt the
   common root vertically, and invalidate state across identity/clock/clip changes.
   Preserve rig, weights, source geometry, controller motion and physical saves.
2. **Anticipatory steps.** Predict touchdown from actual/requested travel, choose
   reachable support patches, sample the swing corridor and construct a clearance
   arc. Integrate controller step/slope/clearance limits. When no valid placement
   exists, report blocked or require a separate traversal action.
3. **Human movement quality.** Refine the existing editable idle/walk/run with
   deliberate weight transfer, heel/toe progression, cadence, acceleration and
   turning. Blend contact acquisition/release, pelvis and torso coherently.
   Review rendered motion from front, side and three-quarter views with the user.
4. **Broader situations.** Stairs, start/stop, reverse/side steps, crouch, jumping
   and landing; collider-local anchors for moving platforms; transported planetary
   frames and authoritative remote contacts. Each needs explicit frame and
   lifecycle contracts before enabling world-space anchors.
5. **Generalization.** Extract proven support/trajectory interfaces, then add a
   quadruped and a wheeled vehicle with their own morphology and solvers. Human
   anatomical names remain in the motion profile, not in the physical query.

## First increment implementation

`Simulation::locomotion_support` reads real collider geometry using a bounded
vertical ray (0.45 m above/below the query), excludes the actor, sensors and
non-fixed bodies, and requires a grounded, non-airborne character controller when present. Legacy
dynamic players require a floor within 8 cm below the physical base and vertical
speed at most 0.5 m/s.
Normals steeper than 45 degrees are rejected. No render geometry or LOD is used.

The game adapts the blended native pose before CPU skinning. Motion-library foot
profiles identify the three joints, stance intervals, sole offset and knee pole.
A center contact plus four footprint probes reject unsupported edges and surface
discontinuities over 3.5 cm. The footprint is currently a world-sized 9 by 15 cm
cross, not a full sole polygon or an anatomical size estimate.

Each foot holds its support point through stance. Contacts are revalidated on
subsequent frames, released on missing/changed support or excessive displacement,
and reset on clip changes, teleports, time reversal, long sample gaps and life
replacement. Cross-fades release contacts until the blend completes. Stance boundaries use a
smooth weight ramp over 0.06 cycle on each side; full-cycle idle support stays
fully weighted. Actor states
are removed when the actor disappears; model reload reconstructs presentation.

The root is lowered by at most 15 cm (in world units) toward the lower support,
with exponential smoothing. Existing root animation is retained. The native IK
then constrains the limbs without stretching bones or moving the collider.
Correction is bounded to 35 cm in world space, 30 cm vertically and the profile's
own native IK limit. There is no support/weight optimization for the pelvis yet.
Terrain-adjusted poses bypass the old clip-only pose cache, avoiding reuse of
another actor's contact corrections. Unconstrained poses retain caching.

This adapter is enabled for ordinary offline sessions, including the disposable
`--animation-preview` session. Remote sessions and transported planetary frames
keep existing playback until their contact-frame contracts are implemented.

## Limits and acceptance

This is reactive stance correction. It does not predict a landing, lift the
swinging foot over obstacles, prevent all limb/body intersections, guarantee
balance, solve moving platforms, or fix the artistic quality of the base clips.
It deliberately rejects questionable support instead of extending reach. Partial
contact rejection can revert to the authored pose; this is not a general collision
solver for the animated mesh. Running flight intervals remain clip-driven.

No new automated tests, verification scripts or harnesses are allowed. Validate
through compilation/static inspection and direct application/MCP use. Physical
support behavior, visual observation and human artistic acceptance are separate.
Use the existing release binary and application locations; do not retain historical
build copies. Preserve parallel renderer/botany changes and human app sessions.

## Validation of the initial implementation

`cargo build --locked --release --bin ignis --example land_of_survivors_app`
completed successfully. Targeted rustfmt and diff whitespace checks passed.
No automated tests, new test cases or verification harnesses were created/run.
The canonical `/Applications/Ignis.app` launch links still target this checkout's
current release binaries; no additional application bundle or build copy was made.

Opened the disposable animation preview through the existing app launcher,
observed the rendered human and flat floor, sent a forward walking input, and
observed the subsequent rendered frame. Closed that preview without saving
character progress. This confirms application startup/render/input integration;
it does not certify stance accuracy, obstacle clearance, motion quality, or
behavior on uneven surfaces. Uneven-ground inspection and artistic acceptance
remain pending, so EAF-238 stays In Progress.

The shared checkout also contained ongoing renderer/botanical representation
work. A few numeric-literal syntax errors and a missing optional sidecar argument
were corrected to unblock compilation, preserving that work's intent. Those
parallel files were excluded from the locomotion commit.
