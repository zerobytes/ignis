# Leaf and floral-bract surfaces

Botanical recipe18 adds optional `edits.<organ>.blade_surface` to native blade
organs. Recipes1..17 remain readable; absence retains the previous surface.
Source curves, organ IDs and the existing manual-edit preservation policy remain
the authoring data. This feature does not create textures or imported geometry.

```json
{"blade_surface":{"asymmetry":0.14,"edge_curl":0.0045,"edge_wave":0.0014,"wave_count":2,"veins":5,"vein_height":0.00034,"vein_sweep":0.26}}
```

Asymmetry varies the two half widths without reducing either to zero. Edge curl,
edge waves and raised veins change actual native vertices in the transported
organ frame, with relief tapering to zero at both ends. Heights are source
metres and follow width scaling; vein sweep curves their paths along the blade.
The two closed skins receive the same relief. This is an authored surface,
not botanical calibration, collision-aware folding or a physical tissue model.

The Vegetation panel exposes these controls for the selected blade under
**Superfície da lâmina / espata**, with preview, apply and cancel. MCP `publish`,
`preview` and `edit_organ` consume the same fields. Saving the botanical source
retains them; normal recipe publication also retains the existing undo path.
`blade_columns` now accepts2..64 transverse divisions, independently of the
existing4..32 longitudinal samples. More subdivisions resolve narrow relief;
coarse representations may approximate or lose individual veins.

The Land of Survivors flower uses32×64 blade intervals, a curved cupped axis,
asymmetric raised veins and softly curled edges. Its planetary LODs derive
transverse, longitudinal and axis resolution from the source, rather than
forcing floral bracts to use the grass-blade resolution. Geometry counts and
captures do not establish interactive FPS or final artistic acceptance.

Validation uses release compilation and direct native authoring/render review.
No automated tests, harnesses or regression scripts were added.
