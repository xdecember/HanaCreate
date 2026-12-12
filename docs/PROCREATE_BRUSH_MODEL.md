# Procreate 5.4.8 brush model (from evidence)
Source: `brush_schema` table, 415 key paths from 394 `Brush.archive` presets.
Observed facts only. Ranges are observed min/max across presets.

## Summary
- Presets: 394
- Key paths: 415
- Top-level keys: 263
- Keys in every preset: 326
- Numeric keys: 210
- Deepest path: 4 steps (`dynamicsPressureAttackCurve.points.NS.objects[]`)

Types: float 177, dict 83, bool 44, string 39, array 38, int 33, data 1.

## Curve shape
29 keys end in `Curve`. Each is a dict with `points`, an array of strings like `{0.000000, 0.000000}`. A reader must parse the pair text. Point counts vary (2 to 4 observed). Example: dynamicsPressureSizeCurve points `{0,0}`, `{1,1}`.

## Roll parameters
10 keys are `*RollParameters` dicts with 4 fields: `mode` (int), `activationFalloff`, `activationOrigin`, `activationRange` (float, often pi-based).

## Saved arrays
`savedPaintSizes`, `savedPaintOpacities`, `savedEraseSizes`, `savedEraseOpacities`, `savedSmudgeSizes`, `savedSmudgeOpacities` are arrays of saved slider values.

## Numeric ranges
| Path | Type | Presets | Min | Max | Distinct |
|---|---|---|---|---|---|
| `alphaThresholdAmount` | float | 394 | 0.0 | 1.0 | 30 |
| `attackRollParameters.activationFalloff` | float | 394 | 0.0 | 1.5707963705062866 | 2 |
| `attackRollParameters.activationOrigin` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `attackRollParameters.activationRange` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `attackRollParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `attackTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `bleedTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 22 |
| `blendMode` | int | 394 | 0.0 | 19.0 | 6 |
| `brightnessTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `burntEdgesAmount` | float | 394 | 0.0 | 1.0 | 83 |
| `burntEdgesBlendMode` | int | 394 | 0.0 | 20.0 | 10 |
| `burntEdgesBlendModeExtended` | int | 394 | 0.0 | 20.0 | 10 |
| `creationDate.NS.time` | float | 394 | 588826819.055782 | 778658695.470947 | 366 |
| `darknessJitterTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 19 |
| `dualBlendMode` | int | 394 | 0.0 | 28.0 | 13 |
| `dualBlendModeExtended` | int | 394 | 0.0 | 34.0 | 13 |
| `dynamicsBlur` | float | 394 | 0.0 | 1.0 | 32 |
| `dynamicsBlurJitter` | float | 394 | 0.0 | 0.24769912660121918 | 19 |
| `dynamicsFalloff` | float | 394 | 0.0 | 0.14717741310596466 | 5 |
| `dynamicsGlazedFlow` | float | 394 | 0.22411924600601196 | 1.0 | 76 |
| `dynamicsJitterDarkness` | float | 394 | 0.0 | 0.8635435104370117 | 36 |
| `dynamicsJitterHue` | float | 394 | 0.0 | 0.4522692561149597 | 52 |
| `dynamicsJitterLightness` | float | 394 | 0.0 | 0.8921729922294617 | 43 |
| `dynamicsJitterOpacity` | float | 394 | 0.0 | 1.0 | 102 |
| `dynamicsJitterSaturation` | float | 394 | 0.0 | 0.271392822265625 | 20 |
| `dynamicsJitterSize` | float | 394 | 0.0 | 1.0 | 131 |
| `dynamicsJitterStrokeDarkness` | float | 394 | 0.0 | 0.10000000149011612 | 17 |
| `dynamicsJitterStrokeHue` | float | 394 | 0.0 | 0.05435070022940636 | 14 |
| `dynamicsJitterStrokeLightness` | float | 394 | 0.0 | 0.10000000149011612 | 16 |
| `dynamicsJitterStrokeSaturation` | float | 394 | 0.0 | 0.009999999776482582 | 3 |
| `dynamicsLoad` | float | 394 | 0.0 | 1.0 | 79 |
| `dynamicsMix` | float | 394 | 0.0 | 1.0 | 63 |
| `dynamicsMixSoftening` | float | 394 | -0.9809584021568298 | 1.0 | 53 |
| `dynamicsPressureBleed` | float | 394 | 0.0 | 1.0 | 104 |
| `dynamicsPressureBleedSpeed` | float | 394 | 0.0 | 1.0 | 54 |
| `dynamicsPressureBrightness` | float | 394 | -0.2073303759098053 | 1.0 | 19 |
| `dynamicsPressureHue` | float | 394 | -0.06991533190011978 | 1.0 | 10 |
| `dynamicsPressureMix` | float | 394 | 0.0 | 1.0 | 88 |
| `dynamicsPressureOpacity` | float | 394 | -0.44079482555389404 | 1.0 | 143 |
| `dynamicsPressureOpacitySpeed` | float | 394 | 0.0 | 1.0 | 103 |
| `dynamicsPressureOpacityTransfer` | float | 394 | 0.0 | 1.0 | 84 |
| `dynamicsPressureResponse` | float | 394 | 0.0 | 1.0 | 42 |
| `dynamicsPressureSaturation` | float | 394 | -0.27494263648986816 | 0.2403714954853058 | 9 |
| `dynamicsPressureSecondaryColor` | float | 394 | 0.0 | 1.0 | 4 |
| `dynamicsPressureShapeRoundness` | float | 394 | 1.0 | 1.0 | 1 |
| `dynamicsPressureShapeRoundnessMinimum` | float | 394 | 0.3525872826576233 | 1.0 | 27 |
| `dynamicsPressureSize` | float | 394 | -0.7500001192092896 | 1.0 | 140 |
| `dynamicsPressureSizeSpeed` | float | 394 | 0.0 | 1.0 | 67 |
| `dynamicsPressureSmoothing` | float | 394 | 0.0 | 0.5537729263305664 | 28 |
| `dynamicsRollBleed` | float | 394 | 0.0 | 0.0 | 1 |
| `dynamicsRollBleedParameters.activationFalloff` | float | 394 | 0.0 | 1.5707963705062866 | 2 |
| `dynamicsRollBleedParameters.activationOrigin` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `dynamicsRollBleedParameters.activationRange` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `dynamicsRollBleedParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `dynamicsRollBrightness` | float | 394 | 0.0 | 0.0 | 1 |
| `dynamicsRollBrightnessParameters.activationFalloff` | float | 394 | 1.5707963705062866 | 1.5707963705062866 | 1 |
| `dynamicsRollBrightnessParameters.activationOrigin` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollBrightnessParameters.activationRange` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollBrightnessParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `dynamicsRollHue` | float | 394 | 0.0 | 0.009999999776482582 | 2 |
| `dynamicsRollHueParameters.activationFalloff` | float | 394 | 0.0 | 1.5707963705062866 | 2 |
| `dynamicsRollHueParameters.activationOrigin` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `dynamicsRollHueParameters.activationRange` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `dynamicsRollHueParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `dynamicsRollOpacity` | float | 394 | 0.0 | 0.0 | 1 |
| `dynamicsRollOpacityParameters.activationFalloff` | float | 394 | 1.5707963705062866 | 1.5707963705062866 | 1 |
| `dynamicsRollOpacityParameters.activationOrigin` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollOpacityParameters.activationRange` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollOpacityParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `dynamicsRollSaturation` | float | 394 | 0.0 | 0.0 | 1 |
| `dynamicsRollSaturationParameters.activationFalloff` | float | 394 | 1.5707963705062866 | 1.5707963705062866 | 1 |
| `dynamicsRollSaturationParameters.activationOrigin` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollSaturationParameters.activationRange` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollSaturationParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `dynamicsRollSecondaryColor` | float | 394 | 0.0 | 1.0 | 2 |
| `dynamicsRollSecondaryColorParameters.activationFalloff` | float | 394 | 1.5707963705062866 | 1.5707963705062866 | 1 |
| `dynamicsRollSecondaryColorParameters.activationOrigin` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollSecondaryColorParameters.activationRange` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollSecondaryColorParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `dynamicsRollSize` | float | 394 | 0.0 | 0.0 | 1 |
| `dynamicsRollSizeParameters.activationFalloff` | float | 394 | 1.5707963705062866 | 1.5707963705062866 | 1 |
| `dynamicsRollSizeParameters.activationOrigin` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollSizeParameters.activationRange` | float | 394 | 3.1415927410125732 | 3.1415927410125732 | 1 |
| `dynamicsRollSizeParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `dynamicsSmudgeAccumulation` | float | 394 | 0.0 | 1.0 | 180 |
| `dynamicsSpeedOpacity` | float | 394 | -0.25217390060424805 | 1.0 | 71 |
| `dynamicsSpeedSize` | float | 394 | -0.6833333373069763 | 1.0 | 66 |
| `dynamicsTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 65 |
| `dynamicsTiltBleed` | float | 394 | 0.0 | 1.0 | 71 |
| `dynamicsTiltBrightness` | float | 394 | -0.019999999552965164 | 0.019999999552965164 | 4 |
| `dynamicsTiltCompression` | float | 394 | 0.0 | 1.0 | 2 |
| `dynamicsTiltGradation` | float | 394 | 0.0 | 1.0 | 74 |
| `dynamicsTiltHue` | float | 394 | -0.009999999776482582 | 0.0 | 2 |
| `dynamicsTiltOpacity` | float | 394 | 0.0 | 1.0 | 76 |
| `dynamicsTiltSaturation` | float | 394 | 0.0 | 0.009999999776482582 | 2 |
| `dynamicsTiltSecondaryColor` | float | 394 | 0.0 | 1.0 | 3 |
| `dynamicsTiltShapeRoundness` | float | 394 | 1.0 | 1.0 | 1 |
| `dynamicsTiltShapeRoundnessMinimum` | float | 394 | 0.0 | 1.0 | 21 |
| `dynamicsTiltSize` | float | 394 | 0.0 | 1.0 | 101 |
| `dynamicsWetAccumulation` | float | 394 | 0.0 | 1.0 | 107 |
| `dynamicsWetnessJitter` | float | 394 | 0.0 | 0.351596862077713 | 23 |
| `eraseOpacity` | float | 394 | 0.0 | 1.0 | 34 |
| `eraseSize` | float | 394 | 0.0 | 1.0 | 216 |
| `extendedBlend` | int | 394 | 0.0 | 19.0 | 6 |
| `extendedBlend2` | int | 394 | 0.0 | 34.0 | 6 |
| `gradationTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 21 |
| `grainBlendMode` | int | 394 | 1.0 | 28.0 | 12 |
| `grainBlendModeExtended` | int | 394 | 1.0 | 34.0 | 12 |
| `grainDepth` | float | 394 | 0.0 | 1.0 | 129 |
| `grainDepthJitter` | float | 394 | 0.0 | 1.0 | 76 |
| `grainDepthMinimum` | float | 394 | 0.0 | 1.0 | 99 |
| `grainOrientation` | int | 394 | 1.0 | 4.0 | 4 |
| `heightAmount` | float | 394 | 0.5 | 0.5 | 1 |
| `heightScale` | float | 394 | 0.1599999964237213 | 0.1599999964237213 | 1 |
| `hoverFill` | int | 394 | 0.0 | 2.0 | 3 |
| `hoverOutline` | int | 394 | 0.0 | 2.0 | 3 |
| `hoverPressure` | float | 394 | 0.009268308989703655 | 1.0 | 110 |
| `hueJitterTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `hueTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `jitterSecondary` | float | 394 | 0.0 | 0.0 | 1 |
| `jitterShapeRoundness` | float | 394 | 0.0 | 0.7581260800361633 | 35 |
| `jitterShapeRoundnessX` | float | 394 | 0.0 | 0.5047600865364075 | 34 |
| `jitterStrokeSecondary` | float | 394 | 0.0 | 1.0 | 3 |
| `lightnessJitterTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 19 |
| `maxOpacity` | float | 394 | 0.2885882556438446 | 1.0 | 56 |
| `maxSize` | float | 394 | 0.009798659943044186 | 16.0 | 261 |
| `metallicAmount` | float | 394 | 0.0 | 1.0 | 7 |
| `metallicScale` | float | 394 | 0.1599999964237213 | 0.7932517528533936 | 6 |
| `minOpacity` | float | 394 | 0.0 | 1.0 | 81 |
| `minSize` | float | 394 | 0.0 | 1.0994802713394165 | 145 |
| `opacityTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 22 |
| `paintOpacity` | float | 394 | 0.3633832335472107 | 1.0 | 12 |
| `paintSize` | float | 394 | 0.018507754430174828 | 1.0 | 368 |
| `pencilTaperEndLength` | float | 394 | 0.0 | 1.0 | 80 |
| `pencilTaperOpacity` | float | 394 | 0.0 | 1.0 | 39 |
| `pencilTaperShape` | float | 394 | 0.0 | 1.0 | 51 |
| `pencilTaperSize` | float | 394 | 0.0 | 1.0 | 57 |
| `pencilTaperStartLength` | float | 394 | 0.0 | 1.0 | 70 |
| `plotFFTSmoothingAmount` | float | 394 | 0.0 | 0.24918091297149658 | 16 |
| `plotFFTSmoothingBias` | float | 394 | 0.0 | 0.20009522140026093 | 4 |
| `plotJitter` | float | 394 | 0.0 | 13.67249870300293 | 117 |
| `plotJitterLongitudinal` | float | 394 | 0.0 | 13.784381866455078 | 106 |
| `plotJitterLongitudinalRollParameters.activationFalloff` | float | 394 | 0.0 | 1.5707963705062866 | 2 |
| `plotJitterLongitudinalRollParameters.activationOrigin` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `plotJitterLongitudinalRollParameters.activationRange` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `plotJitterLongitudinalRollParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `plotJitterLongitudinalTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `plotJitterRollParameters.activationFalloff` | float | 394 | 0.0 | 1.5707963705062866 | 2 |
| `plotJitterRollParameters.activationOrigin` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `plotJitterRollParameters.activationRange` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `plotJitterRollParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `plotJitterTiltAngle` | float | 394 | 0.0 | 0.7048328518867493 | 21 |
| `plotMovingAverageStabilization` | float | 394 | 0.0 | 0.3016633689403534 | 37 |
| `plotSmoothing` | float | 394 | 0.0 | 0.8799999952316284 | 42 |
| `plotSpacing` | float | 394 | 0.0 | 0.7342432141304016 | 221 |
| `plotSpacingJitter` | float | 394 | 0.0 | 2.0569519996643066 | 29 |
| `plotSpacingSpeed` | float | 394 | 0.0 | 3.204662561416626 | 36 |
| `plotSpacingVersion` | int | 394 | 0.0 | 1.0 | 2 |
| `previewPressureMinimum` | float | 394 | 0.0 | 1.0 | 99 |
| `previewPressureScale` | float | 394 | 0.0 | 2.0 | 95 |
| `previewSize` | float | 394 | 0.0 | 1.0 | 272 |
| `previewTiltAngleOffset` | float | 394 | -0.8112537860870361 | 1.0 | 83 |
| `roughnessAmount` | float | 394 | 0.0 | 1.0 | 9 |
| `roughnessScale` | float | 394 | 0.11700565367937088 | 1.3448278903961182 | 8 |
| `saturationJitterTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 19 |
| `saturationTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `savedPaintSizes.NS.objects[]` | float | 1 | 0.24021519720554352 | 0.24021519720554352 | 1 |
| `secondaryColorJitterTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `secondaryColorTiltAngle` | float | 394 | 0.0 | 1.0 | 20 |
| `shapeAngle` | float | 394 | -6.280030250549316 | 1.2339216470718384 | 72 |
| `shapeCount` | float | 394 | 0.0 | 1.0 | 87 |
| `shapeCountJitter` | float | 394 | 0.0 | 0.9389365911483765 | 19 |
| `shapeCountRollParameters.activationFalloff` | float | 394 | 0.0 | 1.5707963705062866 | 2 |
| `shapeCountRollParameters.activationOrigin` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `shapeCountRollParameters.activationRange` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `shapeCountRollParameters.mode` | int | 394 | 1.0 | 1.0 | 1 |
| `shapeCountTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 20 |
| `shapeFilterMode` | int | 394 | 0.0 | 1.0 | 2 |
| `shapeOrientation` | int | 394 | 1.0 | 4.0 | 4 |
| `shapeRollMode` | int | 394 | 0.0 | 1.0 | 2 |
| `shapeRotation` | float | 394 | -1.0 | 1.0 | 14 |
| `shapeRoundness` | float | 394 | 0.11918526887893677 | 1.0 | 34 |
| `shapeRoundnessTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 21 |
| `shapeScatter` | float | 394 | 0.0 | 2.0 | 90 |
| `shapeScatterRollParameters.activationFalloff` | float | 394 | 0.0 | 1.5707963705062866 | 2 |
| `shapeScatterRollParameters.activationOrigin` | float | 394 | -3.141592502593994 | 3.1415927410125732 | 3 |
| `shapeScatterRollParameters.activationRange` | float | 394 | 0.0 | 3.1415927410125732 | 2 |
| `shapeScatterRollParameters.mode` | int | 394 | 0.0 | 1.0 | 2 |
| `sizeTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 23 |
| `smudgeOpacity` | float | 394 | 0.0 | 1.0 | 97 |
| `smudgeSize` | float | 394 | 0.0 | 1.0 | 194 |
| `taperEndLength` | float | 394 | 0.0 | 1.0 | 61 |
| `taperOpacity` | float | 394 | 0.0 | 1.0 | 18 |
| `taperPressure` | float | 394 | 0.0 | 1.0 | 62 |
| `taperShape` | float | 394 | 0.0 | 1.0 | 29 |
| `taperSize` | float | 394 | 0.0 | 1.0 | 29 |
| `taperStartLength` | float | 394 | 0.0 | 1.0 | 61 |
| `taperVersion` | int | 394 | 0.0 | 1.0 | 2 |
| `textureApplication` | int | 394 | 0.0 | 1.0 | 2 |
| `textureBrightness` | float | 394 | -0.75 | 0.75 | 149 |
| `textureContrast` | float | 394 | -0.7571246027946472 | 1.0 | 139 |
| `textureDepthTiltAngle` | float | 394 | 0.0 | 0.4004327058792114 | 22 |
| `textureFilterMode` | int | 394 | 0.0 | 1.0 | 2 |
| `textureMovement` | float | 394 | 0.0 | 1.0 | 106 |
| `textureOrientation` | int | 394 | 1.0 | 4.0 | 4 |
| `textureRotation` | float | 394 | -1.0 | 1.0 | 10 |
| `textureScale` | float | 394 | 0.0 | 16.0 | 251 |
| `textureZoom` | float | 394 | 0.0 | 1.0 | 64 |
| `version` | int | 394 | 4.0 | 4.0 | 1 |
| `wetEdgesAmount` | float | 394 | 0.0 | 1.0 | 74 |

## Non-numeric keys
| Path | Type | Presets | Distinct | Sample |
|---|---|---|---|---|
| `alphaThreshold` | bool | 394 | 2 | false |
| `attackRoll` | bool | 394 | 1 | false |
| `attackRollParameters` | dict | 394 | 1 | dict(4 keys) |
| `attackTilt` | bool | 394 | 1 | false |
| `authorName` | string | 394 | 4 | Procreate |
| `blendGammaCorrect` | bool | 394 | 2 | false |
| `bundledGrainPath` | string | 394 | 195 | Brush-Preset-Hexagon.png |
| `bundledHeightPath` | string | 394 | 1 | $null |
| `bundledMetallicPath` | string | 394 | 5 | $null |
| `bundledRoughnessPath` | string | 394 | 9 | $null |
| `bundledShapePath` | string | 394 | 252 | Brush-Preset-Hex.png |
| `color` | data | 394 | 1 | data(16) |
| `creationDate` | dict | 394 | 1 | dict(1 keys) |
| `darknessJitterTilt` | bool | 394 | 1 | false |
| `dynamicsPressureAttackCurve` | dict | 23 | 1 | dict(1 keys) |
| `dynamicsPressureAttackCurve.points` | dict | 23 | 1 | dict(1 keys) |
| `dynamicsPressureAttackCurve.points.NS.objects` | array | 23 | 3 | list(3) |
| `dynamicsPressureAttackCurve.points.NS.objects[]` | string | 23 | 16 | {1.000000, 1.000000} |
| `dynamicsPressureBleedCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureBleedCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureBleedCurve.points.NS.objects` | array | 394 | 2 | list(2) |
| `dynamicsPressureBleedCurve.points.NS.objects[]` | string | 394 | 14 | {0.000000, 0.000000} |
| `dynamicsPressureBlurCurve` | dict | 4 | 1 | dict(1 keys) |
| `dynamicsPressureBlurCurve.points` | dict | 4 | 1 | dict(1 keys) |
| `dynamicsPressureBlurCurve.points.NS.objects` | array | 4 | 1 | list(3) |
| `dynamicsPressureBlurCurve.points.NS.objects[]` | string | 4 | 3 | {0.000000, 0.000000} |
| `dynamicsPressureBrightnessCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureBrightnessCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureBrightnessCurve.points.NS.objects` | array | 394 | 2 | list(2) |
| `dynamicsPressureBrightnessCurve.points.NS.objects[]` | string | 394 | 5 | {0.000000, 0.000000} |
| `dynamicsPressureCharge` | dict | 31 | 1 | dict(1 keys) |
| `dynamicsPressureCharge.points` | dict | 31 | 1 | dict(1 keys) |
| `dynamicsPressureCharge.points.NS.objects` | array | 31 | 2 | list(3) |
| `dynamicsPressureCharge.points.NS.objects[]` | string | 31 | 24 | {0.243699, 0.000000} |
| `dynamicsPressureDilutionCurve` | dict | 30 | 1 | dict(1 keys) |
| `dynamicsPressureDilutionCurve.points` | dict | 30 | 1 | dict(1 keys) |
| `dynamicsPressureDilutionCurve.points.NS.objects` | array | 30 | 3 | list(2) |
| `dynamicsPressureDilutionCurve.points.NS.objects[]` | string | 30 | 48 | {0.000000, 0.000000} |
| `dynamicsPressureGradeCurve` | dict | 9 | 1 | dict(1 keys) |
| `dynamicsPressureGradeCurve.points` | dict | 9 | 1 | dict(1 keys) |
| `dynamicsPressureGradeCurve.points.NS.objects` | array | 9 | 2 | list(4) |
| `dynamicsPressureGradeCurve.points.NS.objects[]` | string | 9 | 17 | {0.000000, 0.000000} |
| `dynamicsPressureGrainDepthCurve` | dict | 47 | 1 | dict(1 keys) |
| `dynamicsPressureGrainDepthCurve.points` | dict | 47 | 1 | dict(1 keys) |
| `dynamicsPressureGrainDepthCurve.points.NS.objects` | array | 47 | 4 | list(3) |
| `dynamicsPressureGrainDepthCurve.points.NS.objects[]` | string | 47 | 49 | {0.000000, 0.000000} |
| `dynamicsPressureGrainDepthJitterCurve` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureGrainDepthJitterCurve.points` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureGrainDepthJitterCurve.points.NS.objects` | array | 1 | 1 | list(3) |
| `dynamicsPressureGrainDepthJitterCurve.points.NS.objects[]` | string | 1 | 3 | {0.000000, 0.117527} |
| `dynamicsPressureGrainMovementCurve` | dict | 3 | 1 | dict(1 keys) |
| `dynamicsPressureGrainMovementCurve.points` | dict | 3 | 1 | dict(1 keys) |
| `dynamicsPressureGrainMovementCurve.points.NS.objects` | array | 3 | 1 | list(3) |
| `dynamicsPressureGrainMovementCurve.points.NS.objects[]` | string | 3 | 8 | {0.265630, 0.000000} |
| `dynamicsPressureGrainScaleCurve` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureGrainScaleCurve.points` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureGrainScaleCurve.points.NS.objects` | array | 1 | 1 | list(3) |
| `dynamicsPressureGrainScaleCurve.points.NS.objects[]` | string | 1 | 3 | {0.000000, 0.000000} |
| `dynamicsPressureGrainZoomCurve` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureGrainZoomCurve.points` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureGrainZoomCurve.points.NS.objects` | array | 1 | 1 | list(2) |
| `dynamicsPressureGrainZoomCurve.points.NS.objects[]` | string | 1 | 2 | {0.000000, 1.000000} |
| `dynamicsPressureHueCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureHueCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureHueCurve.points.NS.objects` | array | 394 | 1 | list(2) |
| `dynamicsPressureHueCurve.points.NS.objects[]` | string | 394 | 2 | {0.000000, 0.000000} |
| `dynamicsPressureHueJitterCurve` | dict | 7 | 1 | dict(1 keys) |
| `dynamicsPressureHueJitterCurve.points` | dict | 7 | 1 | dict(1 keys) |
| `dynamicsPressureHueJitterCurve.points.NS.objects` | array | 7 | 1 | list(3) |
| `dynamicsPressureHueJitterCurve.points.NS.objects[]` | string | 7 | 5 | {0.000000, 0.000000} |
| `dynamicsPressureOpacityCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureOpacityCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureOpacityCurve.points.NS.objects` | array | 394 | 3 | list(2) |
| `dynamicsPressureOpacityCurve.points.NS.objects[]` | string | 394 | 100 | {0.000000, 0.000000} |
| `dynamicsPressureOpacityJitterCurve` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureOpacityJitterCurve.points` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureOpacityJitterCurve.points.NS.objects` | array | 1 | 1 | list(2) |
| `dynamicsPressureOpacityJitterCurve.points.NS.objects[]` | string | 1 | 2 | {0.000000, 0.000000} |
| `dynamicsPressureOverall` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureOverall.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureOverall.points.NS.objects` | array | 394 | 4 | list(2) |
| `dynamicsPressureOverall.points.NS.objects[]` | string | 394 | 89 | {0.000000, 0.000000} |
| `dynamicsPressurePlotJitterCurve` | dict | 27 | 1 | dict(1 keys) |
| `dynamicsPressurePlotJitterCurve.points` | dict | 27 | 1 | dict(1 keys) |
| `dynamicsPressurePlotJitterCurve.points.NS.objects` | array | 27 | 3 | list(3) |
| `dynamicsPressurePlotJitterCurve.points.NS.objects[]` | string | 27 | 34 | {0.000000, 0.000000} |
| `dynamicsPressurePlotJitterLongitudinalCurve` | dict | 10 | 1 | dict(1 keys) |
| `dynamicsPressurePlotJitterLongitudinalCurve.points` | dict | 10 | 1 | dict(1 keys) |
| `dynamicsPressurePlotJitterLongitudinalCurve.points.NS.objects` | array | 10 | 3 | list(3) |
| `dynamicsPressurePlotJitterLongitudinalCurve.points.NS.objects[]` | string | 10 | 10 | {0.000000, 0.000000} |
| `dynamicsPressurePlotSpacingJitter` | dict | 5 | 1 | dict(1 keys) |
| `dynamicsPressurePlotSpacingJitter.points` | dict | 5 | 1 | dict(1 keys) |
| `dynamicsPressurePlotSpacingJitter.points.NS.objects` | array | 5 | 2 | list(3) |
| `dynamicsPressurePlotSpacingJitter.points.NS.objects[]` | string | 5 | 6 | {0.000000, 0.812836} |
| `dynamicsPressureSaturationCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureSaturationCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureSaturationCurve.points.NS.objects` | array | 394 | 1 | list(2) |
| `dynamicsPressureSaturationCurve.points.NS.objects[]` | string | 394 | 2 | {0.000000, 0.000000} |
| `dynamicsPressureSecondaryColorCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureSecondaryColorCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureSecondaryColorCurve.points.NS.objects` | array | 394 | 1 | list(2) |
| `dynamicsPressureSecondaryColorCurve.points.NS.objects[]` | string | 394 | 3 | {0.000000, 0.000000} |
| `dynamicsPressureShapeRoundessVerticalJitterCurve` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureShapeRoundessVerticalJitterCurve.points` | dict | 1 | 1 | dict(1 keys) |
| `dynamicsPressureShapeRoundessVerticalJitterCurve.points.NS.objects` | array | 1 | 1 | list(3) |
| `dynamicsPressureShapeRoundessVerticalJitterCurve.points.NS.objects[]` | string | 1 | 3 | {0.000000, 0.898086} |
| `dynamicsPressureShapeRoundnessCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureShapeRoundnessCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureShapeRoundnessCurve.points.NS.objects` | array | 394 | 1 | list(2) |
| `dynamicsPressureShapeRoundnessCurve.points.NS.objects[]` | string | 394 | 2 | {0.000000, 0.000000} |
| `dynamicsPressureShapeScatterCurve` | dict | 10 | 1 | dict(1 keys) |
| `dynamicsPressureShapeScatterCurve.points` | dict | 10 | 1 | dict(1 keys) |
| `dynamicsPressureShapeScatterCurve.points.NS.objects` | array | 10 | 2 | list(4) |
| `dynamicsPressureShapeScatterCurve.points.NS.objects[]` | string | 10 | 16 | {0.392578, 0.000000} |
| `dynamicsPressureSizeCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureSizeCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureSizeCurve.points.NS.objects` | array | 394 | 3 | list(2) |
| `dynamicsPressureSizeCurve.points.NS.objects[]` | string | 394 | 40 | {0.000000, 0.000000} |
| `dynamicsPressureSizeJitterCurve` | dict | 9 | 1 | dict(1 keys) |
| `dynamicsPressureSizeJitterCurve.points` | dict | 9 | 1 | dict(1 keys) |
| `dynamicsPressureSizeJitterCurve.points.NS.objects` | array | 9 | 2 | list(3) |
| `dynamicsPressureSizeJitterCurve.points.NS.objects[]` | string | 9 | 18 | {0.000000, 0.749357} |
| `dynamicsPressureSmudgePullCurve` | dict | 60 | 1 | dict(1 keys) |
| `dynamicsPressureSmudgePullCurve.points` | dict | 60 | 1 | dict(1 keys) |
| `dynamicsPressureSmudgePullCurve.points.NS.objects` | array | 60 | 1 | list(3) |
| `dynamicsPressureSmudgePullCurve.points.NS.objects[]` | string | 60 | 67 | {0.000000, 0.000000} |
| `dynamicsPressureStampCountCurve` | dict | 16 | 1 | dict(1 keys) |
| `dynamicsPressureStampCountCurve.points` | dict | 16 | 1 | dict(1 keys) |
| `dynamicsPressureStampCountCurve.points.NS.objects` | array | 16 | 3 | list(3) |
| `dynamicsPressureStampCountCurve.points.NS.objects[]` | string | 16 | 15 | {0.203703, 0.000000} |
| `dynamicsPressureStampCountJitterCurve` | dict | 7 | 1 | dict(1 keys) |
| `dynamicsPressureStampCountJitterCurve.points` | dict | 7 | 1 | dict(1 keys) |
| `dynamicsPressureStampCountJitterCurve.points.NS.objects` | array | 7 | 1 | list(3) |
| `dynamicsPressureStampCountJitterCurve.points.NS.objects[]` | string | 7 | 3 | {0.000000, 0.000000} |
| `dynamicsPressureTransferModulationCurve` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureTransferModulationCurve.points` | dict | 394 | 1 | dict(1 keys) |
| `dynamicsPressureTransferModulationCurve.points.NS.objects` | array | 394 | 3 | list(2) |
| `dynamicsPressureTransferModulationCurve.points.NS.objects[]` | string | 394 | 45 | {0.000000, 0.000000} |
| `dynamicsPressureWetPullCurve` | dict | 10 | 1 | dict(1 keys) |
| `dynamicsPressureWetPullCurve.points` | dict | 10 | 1 | dict(1 keys) |
| `dynamicsPressureWetPullCurve.points.NS.objects` | array | 10 | 3 | list(4) |
| `dynamicsPressureWetPullCurve.points.NS.objects[]` | string | 10 | 13 | {0.000000, 1.000000} |
| `dynamicsRollBleedParameters` | dict | 394 | 1 | dict(4 keys) |
| `dynamicsRollBrightnessParameters` | dict | 394 | 1 | dict(4 keys) |
| `dynamicsRollHueParameters` | dict | 394 | 1 | dict(4 keys) |
| `dynamicsRollOpacityParameters` | dict | 394 | 1 | dict(4 keys) |
| `dynamicsRollSaturationParameters` | dict | 394 | 1 | dict(4 keys) |
| `dynamicsRollSecondaryColorParameters` | dict | 394 | 1 | dict(4 keys) |
| `dynamicsRollSizeParameters` | dict | 394 | 1 | dict(4 keys) |
| `hueJitterTilt` | bool | 394 | 1 | false |
| `importedFromABR` | bool | 394 | 2 | false |
| `legacyNormalDual` | bool | 394 | 2 | false |
| `lightnessJitterTilt` | bool | 394 | 1 | false |
| `maxPressureSizeClamped` | bool | 394 | 2 | false |
| `metallicGrainInverted` | bool | 394 | 2 | false |
| `name` | string | 394 | 393 | Hexavector |
| `oriented` | bool | 394 | 2 | true |
| `pencilTaperSizeLinked` | bool | 394 | 2 | false |
| `pencilTipAnimation` | bool | 394 | 2 | true |
| `plotJitterLongitudinalRoll` | bool | 394 | 1 | false |
| `plotJitterLongitudinalRollParameters` | dict | 394 | 1 | dict(4 keys) |
| `plotJitterLongitudinalTilt` | bool | 394 | 1 | false |
| `plotJitterRoll` | bool | 394 | 1 | false |
| `plotJitterRollParameters` | dict | 394 | 1 | dict(4 keys) |
| `plotJitterTilt` | bool | 394 | 2 | false |
| `previewRenderDisabled` | bool | 394 | 1 | false |
| `previewTiltEnabled` | bool | 394 | 2 | false |
| `previewWetMixEnabled` | bool | 394 | 2 | false |
| `renderingMaxTransfer` | bool | 394 | 2 | false |
| `renderingModulatedTransfer` | bool | 394 | 2 | false |
| `renderingRecursiveMixing` | bool | 394 | 2 | true |
| `roughnessGrainInverted` | bool | 394 | 1 | false |
| `saturationJitterTilt` | bool | 394 | 1 | false |
| `savedEraseOpacities` | dict | 394 | 1 | dict(1 keys) |
| `savedEraseOpacities.NS.objects` | array | 394 | 1 | list(0) |
| `savedEraseSizes` | dict | 394 | 1 | dict(1 keys) |
| `savedEraseSizes.NS.objects` | array | 394 | 1 | list(0) |
| `savedPaintOpacities` | dict | 394 | 1 | dict(1 keys) |
| `savedPaintOpacities.NS.objects` | array | 394 | 1 | list(0) |
| `savedPaintSizes` | dict | 394 | 1 | dict(1 keys) |
| `savedPaintSizes.NS.objects` | array | 394 | 2 | list(0) |
| `savedSmudgeOpacities` | dict | 394 | 1 | dict(1 keys) |
| `savedSmudgeOpacities.NS.objects` | array | 394 | 1 | list(0) |
| `savedSmudgeSizes` | dict | 394 | 1 | dict(1 keys) |
| `savedSmudgeSizes.NS.objects` | array | 394 | 1 | list(0) |
| `secondaryColorJitterTilt` | bool | 394 | 1 | false |
| `shapeAzimuth` | bool | 394 | 2 | false |
| `shapeCountRoll` | bool | 394 | 1 | false |
| `shapeCountRollParameters` | dict | 394 | 1 | dict(4 keys) |
| `shapeCountTilt` | bool | 394 | 1 | false |
| `shapeFilter` | bool | 394 | 2 | true |
| `shapeFlipXJitter` | bool | 394 | 2 | false |
| `shapeFlipYJitter` | bool | 394 | 2 | false |
| `shapeInverted` | bool | 394 | 2 | false |
| `shapeRandomise` | bool | 394 | 2 | true |
| `shapeRoll` | bool | 394 | 2 | false |
| `shapeScatterRoll` | bool | 394 | 1 | false |
| `shapeScatterRollParameters` | dict | 394 | 1 | dict(4 keys) |
| `stamp` | bool | 394 | 2 | false |
| `taperSizeLinked` | bool | 394 | 2 | false |
| `textureDepthTilt` | bool | 394 | 2 | false |
| `textureFilter` | bool | 394 | 2 | true |
| `textureInverted` | bool | 394 | 2 | false |
| `textureOffsetJitter` | bool | 394 | 2 | true |
| `texturizedGrainFollowsCamera` | bool | 394 | 1 | true |

## Proposed mapping to HanaCreate brush parameters
| Procreate key | HanaCreate field | Status |
|---|---|---|
| `name` | `name` | direct |
| `paintSize` | `max_size` | direct |
| `minSize` | `min_size` | direct |
| `paintOpacity` | `max_opacity` | direct |
| `minOpacity` | `min_opacity` | direct |
| `hardness` | `hardness` | direct |
| `flow / dynamicsGlazedFlow` | `flow` | partial |
| `plotSpacing` | `spacing` | partial |
| `plotSmoothing` | `streamline` | partial |
| `dynamicsPressureSmoothing` | `pressure_smoothing` | partial |
| `pressureSize` | `pressure_size` | direct |
| `pressureOpacity` | `pressure_opacity` | direct |
| `dynamicsPressureSizeCurve` | `size_curve` | partial |
| `dynamicsPressureOpacityCurve` | `opacity_curve` | partial |
| `dynamicsPressureOverall` | `pressure_curve` | inferred |
| `shapeRotation` | `shape.rotation` | partial |
| `shapeRoundness` | `shape.roundness` | partial |
| `shapeScatter` | `shape.scatter` | partial |
| `shapeRandomise` | `shape.randomise` | direct |
| `shapeCount` | `shape.count` | partial |
| `grainDepth` | `grain.depth` | direct |
| `textureScale` | `grain.scale` | partial |
| `grainBlendMode` | `grain.mode` | partial |
| `taperSize` | `taper.taperSize` | partial |
| `taperOpacity` | `taper.taperOpacity` | partial |
| `tilt.size/opacity` | `tilt.size/opacity` | partial |
| `bundledShapePath / bundledGrainPath` | `stock.shape/grain` | partial |
| `color (data 16 bytes)` | `author color?` | unknown |
| `blendMode / dualBlendMode` | `extra / rendering` | not mapped |
| `burntEdgesAmount` | `extra` | not mapped |
| `wetEdgesAmount` | `extra` | not mapped |
| `smudgeOpacity` | `extra` | not mapped |
| `rendering*` | `rendering (not in HanaCreate yet)` | not mapped |

Most Procreate keys have no direct HanaCreate field yet. They can be stored in `Brush.extra` (BTreeMap<String,f32>) or used to extend the model later.
