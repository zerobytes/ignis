# Shared indexed templates for field populations — EAF-215

This increment reuses one index list per level for compatible continuous fields,
instead of expanding that list for every planting slot in each spatial block.
It transfers the dictionary principle of shared models into the planetary field
backend. It is NOT the HZMICR02 binary reader, an arbitrary imported-mesh compiler,
or a completed universal optimization dispatcher.

Opt-in: `IGNIS_HORIZON_FIELD_SHARED=1`. Eligibility depends on data: indexed
continuous pack, all level strides equal to one, and representable instance ranges.
No asset/species/name checks. Incompatible fields retain their previous draw path.
Existing generic mesh visibility/instancing and opt-in dictionary consumer retain
their own compatibility gates; they are not replaced by this field experiment.

Regional grass can also request this through persisted
`config.rendering.shared_templates`. It defaults to false, uses the same
eligibility/fallback rules, and is enabled explicitly in Land of Survivors.
Its native project/game loader consumes an offline prepared template package;
see [the game integration](games/land-of-survivors/grama.md).

The index list now contains each template only once. Instance identity decodes
existing block index and planting slot; shader reconstructs the same logical
vertex identity used previously. Original vertices, attributes, masks, density,
transforms, fade/LOD decisions, colors and material shading remain. A storage
binding selects the existing camera/shadow block command list; separate bind
groups keep the passes' commands distinct. Draw count remains per level rather
than per occurrence. There is no CPU-expanded occurrence-reference array.
GPU index allocation becomes independent of the slots per block. CPU source packs
remain resident, and vertex shader planting computations are still repeated.
This increment does NOT promise reduced triangles or vertex invocations.

The existing human launcher accepts:

```
python3 scripts/open_horizon_grass_retriangulation.py --coarse --shared-template
```

Its stamp records the request; actual GPU adoption is exposed as
`adapter.planet_grass.shared_template_instances`. This is an experimental launch
flag, not a persisted gameplay/editor configuration feature. Both ordinary and
shared modes remain available for comparison; no source/save migration.

## Direct native observations

Current release, Apple M4 Pro/Metal, paused Mundo, frozen retri-input.json,
coarse retriangulation active in BOTH modes, FOV75 and identical camera.
Three direct MCP captures per size/mode, initial capture excluded from warm times.
No new tests, cases, harnesses or verification scripts were introduced.

| Counter | Previous | Shared |
| --- | ---: | ---: |
| Field index bytes | 78670848 | 307308 |
| Field GPU bytes | 83966640 | 5603100 |
| Population | 921600 | 921600 |
| Candidate triangles800×600 | 66937344 | 66937344 |
| Candidate triangles2000×1500 | 178675712 | 178675712 |

The measured field GPU allocation falls80.08→5.34MiB (93.33%); indices fall256×.
These are participating field buffers, NOT total app RAM/VRAM, disk storage or
an estimate of savings for every asset. Original source geometry remains on CPU.
At800×600 both select161536sites/631blocks/6draws; at2000×1500 both select
163072sites/637blocks/5draws. Shadows disabled by the original recipe.
Native image inspection shows similar coverage; no pixel equality or temporal
acceptance claim. Shadow pipeline creation is exercised, but actual shadow-casting
field comparison remains pending. Generic stride>1 fields fall back by design.

Warm GPU scene readings800×600: previous45.66–51.92ms/shared36.05–54.60ms;
2000×1500: previous103.66–112.99ms/shared100.05–115.54ms. Another native Ignis
process was active during collection and was preserved. These small samples
cannot establish a FPS gain, regression or30FPS result; do not compare them as
hardware-controlled timings to the preceding day's61ms measurement. Preparation
remains below1ms after warm-up in these captures. Raw replies are in
artifacts/horizon-visibility/shared-observations.json; PNGs shared-{mode}-{width}.

Next requirements: prepare per-occurrence state once, compact eligible occurrences
before vertex expansion, and connect reusable compiled representations across
backend adapters. Generality means capability-based choices with valid fallbacks;
it does not mean forcing every representation onto animation/transparency/terrain
without their corresponding contracts. Keep this path opt-in until human motion
review and representative uncontended performance justify promotion.

The final explicit WGSL entry-point revision also built and captured successfully:
shared-final-observations.json confirms the same counts/bytes and actual adoption.
Its single capture is cold (shader/resource preparation), so its timing is not
included in the warm comparison above. Source/CPU caches and the existing active
human Ignis window were retained. The launcher uses the one canonical installed
app and adds no build copies. Full HZMICR02 consumption and universal automatic
asset dispatch remain open requirements, not completed by this increment.
