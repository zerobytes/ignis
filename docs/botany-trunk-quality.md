# Procedural trunk resolution

In a species profile with a structural cable network, set
`settings.cable_network.trunk_quality` to `economy`, `intermediate` or
`aaa`. The same network settings are available in the botany editor and
through GenerateIndividual, LoadSpecies and SetCableNetwork. This is an
authoring choice for the rest mesh. Horizon's distance levels remain
separate.

- Economy keeps the original extraction lattice.
- Intermediate splits long stem edges once, down to a target length of
  55% of the configured lattice cell at plant scale.
- AAA repeats this pass at 30.25% of the original spacing. The number of
  new faces depends on actual edge lengths and which edges belong to
  the trunk. Existing plant budgets still apply.

Set `trunk_relief` between 0 and 0.14 to control bark displacement relative
to the local stem radius. Start around 0.06. Zero keeps the original
surface and disables the new grain chart. Both settings default to the
legacy behavior when omitted. Select a nonzero amplitude to see new bark
forms rather than just extra vertices.

The same seed drives the main flutes and bud scars at all three levels.
Higher levels add progressively finer grooves. A stem-relative coordinate
field fades out at the root crown and first branch insertion. The existing
collar code owns the crown. Splits are shared across adjacent triangles
and interpolate the original material coordinates. Use fiber mapping for
the cylindrical grain chart. Shading, bark palette and fine texture are
controlled separately by the species bark material.

As with other changes to the cable network, changing its parameters can
invalidate manual point addresses. Use an unsculpted procedural source.
