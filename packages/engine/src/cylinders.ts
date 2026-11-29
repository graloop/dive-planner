import { BAR_PER_PSI, LITRES_PER_CUBIC_FOOT } from '@dive-planner/units';

/**
 * A cylinder as the engine sees it: internal (water) volume and rated working
 * pressure. Gas held is volume × pressure (ideal gas; a real-gas correction is
 * planned before trimix support).
 */
export interface Cylinder {
  readonly name: string;
  readonly waterVolumeL: number;
  readonly workingPressureBar: number;
}

/**
 * An imperial cylinder is sold by the gas it holds at its working pressure
 * (an AL80 holds 77.4 cu ft at 3000 psi). Its equivalent water volume is that
 * gas divided by the working pressure, so a full fill shows its rated volume.
 */
export function imperialCylinder(name: string, ratedCuFt: number, workingPsi: number): Cylinder {
  const workingPressureBar = workingPsi * BAR_PER_PSI;
  return {
    name,
    waterVolumeL: (ratedCuFt * LITRES_PER_CUBIC_FOOT) / workingPressureBar,
    workingPressureBar,
  };
}

export function metricCylinder(
  name: string,
  waterVolumeL: number,
  workingPressureBar: number,
): Cylinder {
  return { name, waterVolumeL, workingPressureBar };
}

/** Common single and twin back-gas cylinders. */
export const CYLINDER_PRESETS: readonly Cylinder[] = [
  metricCylinder('10 L, 232 bar', 10, 232),
  metricCylinder('12 L, 232 bar', 12, 232),
  metricCylinder('12 L, 300 bar', 12, 300),
  metricCylinder('15 L, 232 bar', 15, 232),
  metricCylinder('Twin 7 L, 300 bar', 14, 300),
  metricCylinder('Twin 12 L, 232 bar', 24, 232),
  imperialCylinder('AL63 (63 cu ft, 3000 psi)', 63, 3000),
  imperialCylinder('AL80 (77.4 cu ft, 3000 psi)', 77.4, 3000),
  imperialCylinder('HP100 (100 cu ft, 3442 psi)', 100, 3442),
  imperialCylinder('HP120 (120 cu ft, 3442 psi)', 120, 3442),
  imperialCylinder('LP85 (85 cu ft, 2640 psi)', 85, 2640),
  imperialCylinder('Double HP100 (200 cu ft, 3442 psi)', 200, 3442),
];

/** Free gas (litres at surface pressure) held at a pressure. */
export function gasVolumeL(cylinder: Cylinder, pressureBar: number): number {
  return cylinder.waterVolumeL * pressureBar;
}

/** Pressure a cylinder drops by when a volume of free gas leaves it. */
export function pressureForVolumeBar(cylinder: Cylinder, volumeL: number): number {
  return volumeL / cylinder.waterVolumeL;
}
