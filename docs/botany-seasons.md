# Optional botanical seasons and leaf turnover

Approved contract: shared world calendar distinct from plant age; independently
optional flowering, budding, palette, seasonal shedding and ordinary longevity.
Defaults do not alter existing sources. Leaf generations persist, pruning cannot
restore a fallen generation, and repeated dates do not duplicate detachments.
Snapshots/preview do not rewind gameplay or erase saved interventions.

Implementation/static cost plan: native deterministic per-leaf event dates,
transactional calendar advances and ordinary native bake/representation invalidation.
Explicit work/residency budgets must fail before mutation or report visual
aggregation; no hidden artistic population cap. Fallen leaves use native skinned
mesh chunks and existing animation, rather than a rigid body per leaf or a tree
rebuild every display frame. Landed leaves can share static chunks; expiry controls
residency. Flat authored ground and wind-at-detachment are the initial lightweight
transport model, not collision/hydrology or rigid-body physics. Calendar steps are
explicit through the shared API; no implicit wall-clock advance is enabled.

No new automated tests, cases or harnesses; compile/static analysis and direct
native MCP authoring/captures/save-load/undo inspection under the current user rule.

## Authoring API

`Botany` operation `{"kind":"seasons","action":...}` accepts:

- `set_calendar`: `calendar` with absolute `day`, `year_days`, annual `starts`,
  `offset_days`, `seconds_per_day` and `wind_m_s`.
- `set_profile`: `prefix`, optional `profile`; every rule may be `null` independently.
- `set_preset`: `prefix`, `preset`: `deciduous`, `evergreen`, `continuous_flower`, `none`.
- `advance`: absolute `day`, monotonic, shared by all configured plants. Repeating
  the current date is a no-op. Calendar and biological age have independent APIs.
- `preview`: absolute `day`; presentation only, including backwards comparisons.
  Cancel with `cancel_preview`; use undo to restore an actual saved previous state.
- `shed`: `prefix`, `fraction` for an explicit detachment now.
- `inspect`: clock, profiles, counts, residency omissions and ground model.

The Vegetation panel exposes these same actions under “Estações e renovação foliar”.
The profile editor accepts annual windows (phases0..1, wrapping allowed), ordered
palette keys with matching year seam, leaf longevity/variation, retained fraction,
expansion duration, falling/ground flags, transport and decomposition/residency.
No profile means unchanged legacy behavior; flowering `always` keeps flowers visible alongside the native fruit cycle, while
`null` retains the original reproductive schedule. Seasonal fruit growth follows flowering
and uses the existing fruit/ripe durations; seasonal harvest identities are separate
from legacy schedule cohorts. Dead individuals cannot flower.

Recipe35/scene139/replay149 store the state; material library5 stores optional hue.
GPU material size and vertex layouts are unchanged. Existing palettes/textures
retain their luminance variation and relief. Fallen leaves retain their geometry,
identity, detachment date and wind. Fully landed chunks are static geometry;
airborne chunks use at most128 native bones each and settle onto `ground_y`.
Decay shrinks old litter over its final35% of lifetime before expiration.
`max_visible` limits visual residency and reports omitted records; biological drop
counts remain. Event/geometry budgets refuse the transaction atomically.

Current scope: explicit calendar advancement, flat authored ground, no terrain
collision, no automatic wall-clock/game-clock subscription. Backward preview
reconstructs presentation from the current source, not a replay of old interventions
or exact historical litter. Manual sculpture changes are refused until an explicit
preservation policy is chosen. Existing botanical LODs honor regenerate_on_edit after canopy changes; failures
fall back to full source. Independently prepared render packages become stale
safely and can be prepared again; litter is excluded from tree LODs.


## Native example and observed behavior

Run `python3 scripts/create_seasonal_garden.py` to author the functional three-plant
scene, four seasonal views and a detached-leaf view under `artifacts/botany-seasons`.
The small source examples intentionally isolate behavior rather than botanical
fidelity. Open `garden.scene.json` and the Vegetation seasonal panel to edit them.

Direct MCP inspection of the garden: plátano60 tracked blades, pine90 needles,
ornamental80 blades. Day240:47/18/65 detached; day300:60/26/89; day425:60/40/127.
Repeating day240 preserved counts; backwards preview left the saved day240 intact;
undo restored day60 and zero detachments; redo and save/load restored day240 with
identical drop/litter counts. Native images show autumn hue and winter leaf loss,
an evergreen retaining foliage, and continuous ornamental flowers.

This is direct authoring/inspection, not a new automated test suite. Artistic
acceptance and gameplay performance are separate from these functional results.

Living-tree inspection also produced10 flowers at day40,10 growing fruits at
80 and10 ripe fruits at170. Harvesting node0/cohort0 left9 attached after save/load.
Existing botanical LOD regeneration remained valid: the plátano changed from
42,484 source triangles (LODs2,336/1,284/870) to12,532 in autumn
(LODs1,574/684/528). These are geometry counts, not FPS claims.

Final native build4a8ee1dd4fbaa181 also handled a .9→.1 flowering window at
world day20 (9 flowers from the previous annual cohort), then9 ripe fruits at140.
Continuous flowering coexisted with9 native ripe fruits; harvesting one preserved
all9 flowers and8 fruits after save/load. Captures were refreshed on this build.
