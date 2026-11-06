# Botanical attachment and radius controls

Recipe19 adds three optional authoring controls. Existing recipes retain their
previous placement and taper when these fields are absent.

* `settings.require_single_root`: require exactly one root in the source organ
  graph. Existing parent-order validation makes every other organ a descendant.
  This is opt-in: a groundcover cluster may intentionally contain many roots.
* `edits.<organ>.snap_to_parent`: place the child's base at the evaluated parent
  frame at `insertion`, without preserving a gap from the original control
  polygon or adding the legacy leaf radial offset. The parent must exist and
  the explicit translation offset must be zero. Parent length, curvature and
  rotation edits move this attachment through the normal native pose graph.
* `edits.<axis>.radius_profile`:2..32 ordered `[u,multiplier]` keys spanning0..1.
  Positive finite multipliers replace the usual longitudinal taper, with smooth
  interpolation. Source radius, instance/recipe scaling and ellipticity still
  apply. Competing wood-surface/cable-volume profiles are rejected. Anatomical
  profile keys retain their rings when ordinary axial tessellation is reduced.

The Vegetation panel shows the number of root organs and the single-root option.
The selected child's support and base-pinning checkbox appear with organ edits;
axis organs expose editable radius keys. Preview/apply/cancel use the same
recipe and `edit_organ` operations as MCP, including undo and source persistence.

Land of Survivors uses a shared floral socket at `[.018,.64,.005]`, radius.0046m.
Its green stalk widens near the tip to this radius; the cream spadix starts at
the same socket and radius. The white spathe is a pinned child of the spadix.
All three use the same regional planting transform and height scale. Source
generation derives their coordinates from the common socket; none of the
components chooses its own random placement. The flower's source has one root,
rather than two independent organs separated from the stalk by about15mm.

The green stalk and cream floral axis remain independently coloured mesh skins
meeting at their authored socket. This is not a general welded multi-material
union, and the graph guard alone does not certify geometric contact or absence
of self-intersections. Inspect the actual node from multiple views. Native
captures include `games/land-of-survivors/artifacts/grass/flower-attachment.png`.
No new automated tests, harnesses or regression scripts belong to this change.
