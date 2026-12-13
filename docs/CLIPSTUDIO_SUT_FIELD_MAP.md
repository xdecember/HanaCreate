# Clip Studio Paint .sut field map

Each field in a Clip Studio Paint `.sut` file, with the HanaCreate engine field it drives or `unmapped`.

| Measure | Value |
|---|---:|
| Variant fields | 187 |
| Node fields | 24 |
| Total fields | 211 |
| Mapped to HanaCreate | 105 |
| Unmapped | 106 |

## Variant table (brush settings)

| CSP field | Types | HanaCreate engine field | Status |
|---|---|---|---|
| `AntiAlias` | int | — | unmapped (not read by csp.rs) |
| `BrushAdjustFlowByInterval` | int | — | unmapped (not read by csp.rs) |
| `BrushAdjustVelocity` | int | — | unmapped (not read by csp.rs) |
| `BrushAtLeast1Pixel` | int | — | unmapped (not read by csp.rs) |
| `BrushAutoIntervalType` | int | spacing mode (fixed vs auto interval) | mapped (gates whether BrushInterval is used) |
| `BrushBlendPatternByDarken` | int | — | unmapped (not read by csp.rs) |
| `BrushBlur` | float | — | unmapped (not read by csp.rs) |
| `BrushBlurEffector` | blob | — | unmapped (not read by csp.rs) |
| `BrushBlurLinkSize` | int | — | unmapped (not read by csp.rs) |
| `BrushBlurUnit` | int | — | unmapped (not read by csp.rs) |
| `BrushChangeColorTarget` | int | — | unmapped (not read by csp.rs) |
| `BrushChangePatternColor` | int | — | unmapped (not read by csp.rs) |
| `BrushChangeStrokeColor` | int | — | unmapped (not read by csp.rs) |
| `BrushColorMixingMode` | int | mix.mode | mapped (CspMix) |
| `BrushContinuousPlot` | int | — | unmapped (not read by csp.rs) |
| `BrushEnableSnap` | int | — | unmapped (not read by csp.rs) |
| `BrushEraseAllLayer` | int | — | unmapped (not read by csp.rs) |
| `BrushFlow` | int | flow | mapped (CspBrush.flow, percent) |
| `BrushFlowEffector` | blob | pen.flow | mapped (CspPen.flow dynamics) |
| `BrushHardness` | int | hardness | mapped (CspBrush.hardness, percent) |
| `BrushHueChange` | int | — | unmapped (not read by csp.rs) |
| `BrushHueChangeEffector` | blob | — | unmapped (not read by csp.rs) |
| `BrushInLength` | float | taper.start | mapped (length in px or mm) |
| `BrushInLengthUnit` | int | taper.start unit | mapped (0 px, 2 mm) |
| `BrushInOutBySpeed` | int | — | unmapped (not read by csp.rs) |
| `BrushInOutTarget` | blob | taper.size, taper.opacity | mapped (which of size/opacity/flow taper) |
| `BrushInOutType` | int | taper (of_stroke) | mapped (1 = share of stroke) |
| `BrushInRatio` | float | taper.start | mapped (share of stroke) |
| `BrushInterval` | float | spacing | mapped (CspBrush.spacing) |
| `BrushIntervalEffector` | blob | — | unmapped (not read by csp.rs) |
| `BrushLMSLinearity` | int | — | unmapped (not read by csp.rs) |
| `BrushMixAlpha` | int | mix.alpha | mapped (CspMix) |
| `BrushMixAlphaEffector` | blob | mix.alpha_by | mapped (CspMix) |
| `BrushMixColor` | int | mix.color | mapped (CspMix) |
| `BrushMixColorEffector` | blob | mix.color_by | mapped (CspMix) |
| `BrushMixColorExtension` | int | mix.extension | mapped (CspMix) |
| `BrushOpacityEffector` | blob | pen.opacity | mapped (CspPen.opacity dynamics) |
| `BrushOutLength` | float | taper.end | mapped (length in px or mm) |
| `BrushOutLengthUnit` | int | taper.end unit | mapped (0 px, 2 mm) |
| `BrushOutRatio` | float | taper.end | mapped (share of stroke) |
| `BrushPatternImageArray` | blob | tip_pngs / shape | mapped (tip pictures from material) |
| `BrushPatternNameVersion` | int | — | unmapped (not read by csp.rs) |
| `BrushPatternOrderType` | int | — | unmapped (not read by csp.rs) |
| `BrushPatternOrderType2` | int | — | unmapped (not read by csp.rs) |
| `BrushPatternReverseHorizontal` | int | — | unmapped (not read by csp.rs) |
| `BrushPatternReverseVertical` | int | — | unmapped (not read by csp.rs) |
| `BrushRevision` | int | — | unmapped (not read by csp.rs) |
| `BrushRevisionBezier` | int | — | unmapped (not read by csp.rs) |
| `BrushRevisionBySpeed` | int | — | unmapped (not read by csp.rs) |
| `BrushRevisionByViewScale` | int | — | unmapped (not read by csp.rs) |
| `BrushRibbon` | int | ribbon | mapped (CspBrush.ribbon) |
| `BrushRotation` | float | angle | mapped (CspBrush.angle, radians) |
| `BrushRotationEffector` | int | follows, random_turn | mapped (turns with stroke / at random) |
| `BrushRotationEffectorInSpray` | int | spray.follows, spray.random_turn | mapped (spray turn flags) |
| `BrushRotationInSpray` | float | spray.angle | mapped (CspSpray.angle) |
| `BrushRotationRandomInSpray` | int | spray.random_turn | mapped (CspSpray.random_turn) |
| `BrushRotationRandomScale` | int | random_turn | mapped (CspBrush.random_turn) |
| `BrushSaturationChange` | int | — | unmapped (not read by csp.rs) |
| `BrushSaturationChangeEffector` | blob | — | unmapped (not read by csp.rs) |
| `BrushSharpenCorner` | int | — | unmapped (not read by csp.rs) |
| `BrushSize` | float | size | mapped (CspBrush.size, px or mm) |
| `BrushSizeEffector` | blob | pen.size | mapped (CspPen.size dynamics) |
| `BrushSizeSyncViewScale` | int | — | unmapped (not read by csp.rs) |
| `BrushSizeUnit` | int | size unit | mapped (0 px, 2 mm) |
| `BrushSprayBias` | int | spray.bias | mapped (CspSpray.bias) |
| `BrushSprayDensity` | int | spray.density | mapped (CspSpray.density) |
| `BrushSprayDensityEffector` | blob | spray.density_by | mapped (CspSpray.density_by) |
| `BrushSprayFixedPointArray` | null | — | unmapped (not read by csp.rs) |
| `BrushSpraySize` | float | spray.particle | mapped (CspSpray.particle) |
| `BrushSpraySizeEffector` | blob | — | unmapped (not read by csp.rs) |
| `BrushSpraySizeSyncBrushSize` | int | — | unmapped (not read by csp.rs) |
| `BrushSpraySizeUnit` | int | spray.particle unit | mapped (0 px, 2 mm) |
| `BrushSprayUseFixedPoint` | int | — | unmapped (not read by csp.rs) |
| `BrushStrokeHueChange` | int | — | unmapped (not read by csp.rs) |
| `BrushStrokeSaturationChange` | int | — | unmapped (not read by csp.rs) |
| `BrushStrokeSubColor` | int | — | unmapped (not read by csp.rs) |
| `BrushStrokeValueChange` | int | — | unmapped (not read by csp.rs) |
| `BrushSubColor` | int | — | unmapped (not read by csp.rs) |
| `BrushSubColorEffector` | blob | — | unmapped (not read by csp.rs) |
| `BrushThickness` | int | roundness | mapped (CspBrush.roundness) |
| `BrushThicknessEffector` | blob | pen.thickness | mapped (CspPen.thickness dynamics) |
| `BrushUseIn` | int | taper.start | mapped (on/off) |
| `BrushUseOut` | int | taper.end | mapped (on/off) |
| `BrushUsePatternImage` | int | tip_pngs | mapped (use pattern image flag) |
| `BrushUseReferLayer` | int | — | unmapped (not read by csp.rs) |
| `BrushUseRevision` | int | — | unmapped (not read by csp.rs) |
| `BrushUseSpray` | int | spray | mapped (on/off) |
| `BrushUseVectorEraser` | int | — | unmapped (not read by csp.rs) |
| `BrushUseVectorMagnet` | int | — | unmapped (not read by csp.rs) |
| `BrushUseWaterColor` | int | watercolor.use_water_color | mapped (CspWatercolor) |
| `BrushUseWaterColor2` | int | watercolor.use_water_color2 | mapped (CspWatercolor) |
| `BrushUseWaterEdge` | int | watercolor.use_water_edge | mapped (CspWatercolor) |
| `BrushValueChange` | int | — | unmapped (not read by csp.rs) |
| `BrushValueChangeEffector` | blob | — | unmapped (not read by csp.rs) |
| `BrushVectorEraserReferAllLayer` | int | — | unmapped (not read by csp.rs) |
| `BrushVectorEraserType` | int | — | unmapped (not read by csp.rs) |
| `BrushVectorMagnetPower` | int | — | unmapped (not read by csp.rs) |
| `BrushVerticalThicknes` | int | flattened_vertically | mapped (CspBrush.flattened_vertically) |
| `BrushWaterColor` | int | watercolor.water_color | mapped (CspWatercolor) |
| `BrushWaterEdgeAfterDrag` | int | watercolor.water_edge_after_drag | mapped (CspWatercolor) |
| `BrushWaterEdgeAlphaPower` | int | watercolor.water_edge_alpha_power | mapped (CspWatercolor) |
| `BrushWaterEdgeBlur` | float | watercolor.water_edge_blur | mapped (CspWatercolor) |
| `BrushWaterEdgeBlurUnit` | int | watercolor.water_edge_blur_unit | mapped (CspWatercolor) |
| `BrushWaterEdgeRadius` | float | watercolor.water_edge_radius | mapped (CspWatercolor) |
| `BrushWaterEdgeRadiusUnit` | int | watercolor.water_edge_radius_unit | mapped (CspWatercolor) |
| `BrushWaterEdgeValuePower` | int | watercolor.water_edge_value_power | mapped (CspWatercolor) |
| `ChangeRGBByDual` | int | — | unmapped (not read by csp.rs) |
| `CompositeMode` | int | — | unmapped (not read by csp.rs) |
| `DualAdjustFlowByInterval` | int | — | unmapped (not read by csp.rs) |
| `DualAntiAlias` | int | — | unmapped (not read by csp.rs) |
| `DualAutoIntervalType` | int | dual (spacing mode) | mapped (CspDualBrush) |
| `DualBlendPatternByDarken` | int | — | unmapped (not read by csp.rs) |
| `DualBlendPatternByDarken2` | int | — | unmapped (not read by csp.rs) |
| `DualBrushCompositeMode` | int | — | unmapped (not read by csp.rs) |
| `DualContinuousPlot` | int | — | unmapped (not read by csp.rs) |
| `DualFlow` | int | dual.flow | mapped (CspDualBrush) |
| `DualFlowEffector` | blob | dual.pen.flow | mapped (CspDualBrush) |
| `DualHardness` | int | dual.hardness | mapped (CspDualBrush) |
| `DualInterval` | float | dual.spacing | mapped (CspDualBrush) |
| `DualIntervalEffector` | blob | — | unmapped (not read by csp.rs) |
| `DualPatternImageArray` | blob | dual.tip_pngs | mapped (CspDualBrush) |
| `DualPatternOrderType` | int | — | unmapped (not read by csp.rs) |
| `DualPatternReverseHorizontal` | int | — | unmapped (not read by csp.rs) |
| `DualPatternReverseVertical` | int | — | unmapped (not read by csp.rs) |
| `DualRibbon` | int | dual.ribbon | mapped (CspDualBrush) |
| `DualRotation` | float | dual.angle | mapped (CspDualBrush) |
| `DualRotationEffector` | int | dual.follows, dual.random_turn | mapped (CspDualBrush) |
| `DualRotationEffectorInSpray` | int | dual.spray.follows, dual.spray.random_turn | mapped (CspDualBrush) |
| `DualRotationInSpray` | float | dual.spray.angle | mapped (CspDualBrush) |
| `DualRotationRandomInSpray` | int | dual.spray.random_turn | mapped (CspDualBrush) |
| `DualRotationRandomScale` | int | dual.random_turn | mapped (CspDualBrush) |
| `DualSize` | float | dual.size | mapped (CspDualBrush) |
| `DualSizeEffector` | blob | dual.pen.size | mapped (CspDualBrush) |
| `DualSizeUnit` | int | dual.size unit | mapped (CspDualBrush) |
| `DualSprayBias` | int | dual.spray.bias | mapped (CspDualBrush) |
| `DualSprayDensity` | int | dual.spray.density | mapped (CspDualBrush) |
| `DualSprayDensityEffector` | blob | dual.spray.density_by | mapped (CspDualBrush) |
| `DualSprayFixedPointArray` | null | — | unmapped (not read by csp.rs) |
| `DualSpraySize` | float | dual.spray.particle | mapped (CspDualBrush) |
| `DualSpraySizeEffector` | blob | — | unmapped (not read by csp.rs) |
| `DualSpraySizeSyncBrushSize` | int | — | unmapped (not read by csp.rs) |
| `DualSpraySizeUnit` | int | dual.spray.particle unit | mapped (CspDualBrush) |
| `DualSprayUseFixedPoint` | int | — | unmapped (not read by csp.rs) |
| `DualTextureBrightness` | int | dual.texture.brightness | mapped (CspDualBrush) |
| `DualTextureCompositeMode` | int | dual.texture.mode | mapped (CspDualBrush) |
| `DualTextureContrast` | int | dual.texture.contrast | mapped (CspDualBrush) |
| `DualTextureDensity` | int | dual.texture.density | mapped (CspDualBrush) |
| `DualTextureDensityEffector` | blob | dual.pen.texture_density | mapped (CspDualBrush) |
| `DualTextureForPlot` | int | — | unmapped (not read by csp.rs) |
| `DualTextureImage` | null | dual.texture.pngs | mapped (CspDualBrush) |
| `DualTextureReverseDensity` | int | dual.texture.reverse | mapped (CspDualBrush) |
| `DualTextureRotate` | float | dual.texture.rotation | mapped (CspDualBrush) |
| `DualTextureScale` | float | dual.texture.scale | mapped (CspDualBrush) |
| `DualTextureStressDensity` | int | dual.texture.emphasized | mapped (CspDualBrush) |
| `DualThickness` | int | dual.roundness | mapped (CspDualBrush) |
| `DualThicknessEffector` | blob | dual.pen.thickness | mapped (CspDualBrush) |
| `DualUsePatternImage` | int | dual (use pattern image flag) | mapped (CspDualBrush) |
| `DualUseSpray` | int | dual.spray | mapped (CspDualBrush) |
| `DualVerticalThicknes` | int | dual.flattened_vertically | mapped (CspDualBrush) |
| `FillColorMargin` | float | — | unmapped (not read by csp.rs) |
| `FillExpandLength` | float | — | unmapped (not read by csp.rs) |
| `FillExpandLengthUnit` | int | — | unmapped (not read by csp.rs) |
| `FillExpandType` | int | — | unmapped (not read by csp.rs) |
| `FillReferVectorCenter` | int | — | unmapped (not read by csp.rs) |
| `FillUseExpand` | int | — | unmapped (not read by csp.rs) |
| `FlickerReduction` | int | — | unmapped (not read by csp.rs) |
| `FlickerReductionBySpeed` | int | — | unmapped (not read by csp.rs) |
| `FlickerReductionBySpeedType` | int | — | unmapped (not read by csp.rs) |
| `Opacity` | int | opacity | mapped (CspBrush.opacity, percent) |
| `Stickness` | int | — | unmapped (not read by csp.rs) |
| `SyncDualBrushSize` | int | — | unmapped (not read by csp.rs) |
| `TextureBrightness` | int | texture.brightness | mapped (CspTexture.brightness) |
| `TextureCompositeMode` | int | texture.mode | mapped (TextureMode) |
| `TextureContrast` | int | texture.contrast | mapped (CspTexture.contrast) |
| `TextureDensity` | int | texture.density | mapped (CspTexture.density) |
| `TextureDensityEffector` | blob | pen.texture_density | mapped (CspPen.texture_density) |
| `TextureForPlot` | int | — | unmapped (not read by csp.rs) |
| `TextureImage` | blob | texture.pngs | mapped (texture pictures from material) |
| `TextureReverseDensity` | int | texture.reverse | mapped (CspTexture.reverse) |
| `TextureRotate` | float | texture.rotation | mapped (CspTexture.rotation) |
| `TextureScale2` | float | texture.scale | mapped (CspTexture.scale) |
| `TextureStressDensity` | int | texture.emphasized | mapped (CspTexture.emphasized) |
| `UseDualBrush` | int | dual (CspDualBrush, gated) | mapped (CspDualBrush) |
| `VariantID` | int | — | unmapped (not read by csp.rs) |
| `VariantShowParam` | blob | — | unmapped (not read by csp.rs) |
| `VariantShowSeparator` | int | — | unmapped (not read by csp.rs) |
| `_PW_ID` | int | — | unmapped (not read by csp.rs) |

## Node table (brush metadata and links)

| CSP field | Types | HanaCreate engine field | Status |
|---|---|---|---|
| `_PW_ID` | int | — | unmapped (metadata, not a paint setting) |
| `NodeUuid` | blob | — | unmapped (metadata, not a paint setting) |
| `NodeName` | text | CspBrush.name | mapped (brush name) |
| `NodeShortCutKey` | int | — | unmapped (metadata, not a paint setting) |
| `NodeLock` | int | — | unmapped (metadata, not a paint setting) |
| `NodeInputOp` | int | — | unmapped (metadata, not a paint setting) |
| `NodeOutputOp` | int | — | unmapped (metadata, not a paint setting) |
| `NodeRangeOp` | int | — | unmapped (metadata, not a paint setting) |
| `NodeIcon` | int | — | unmapped (metadata, not a paint setting) |
| `NodeIconColor` | int | — | unmapped (metadata, not a paint setting) |
| `NodeHidden` | int | — | unmapped (metadata, not a paint setting) |
| `NodeInstalledState` | int | — | unmapped (metadata, not a paint setting) |
| `NodeInstalledVersion` | int | — | unmapped (metadata, not a paint setting) |
| `NodeHideByGrade` | int | — | unmapped (metadata, not a paint setting) |
| `NodeDefaultIdentifier` | int | — | unmapped (metadata, not a paint setting) |
| `NodeMaterialIDExists` | int | — | unmapped (metadata, not a paint setting) |
| `NodeMaterialContentID` | int | — | unmapped (metadata, not a paint setting) |
| `NodeMaterialUuid` | text | — | unmapped (metadata, not a paint setting) |
| `NodeNextUuid` | blob | — | unmapped (metadata, not a paint setting) |
| `NodeFirstChildUuid` | blob | — | unmapped (metadata, not a paint setting) |
| `NodeSelectedUuid` | blob | — | unmapped (metadata, not a paint setting) |
| `NodeVariantID` | int | variant lookup | mapped (selects the Variant row) |
| `NodeInitVariantID` | int | default variant | mapped (fallback Variant row) |
| `NodeCustomIcon` | null | — | unmapped (metadata, not a paint setting) |
