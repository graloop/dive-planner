import { AIR, fN2, type GasMix } from './gas.ts';
import { ZHL16C, type Compartment } from './zhl16c.ts';

/** Water vapour pressure in the lungs at 37 °C, as used by Bühlmann. */
export const WATER_VAPOUR_PRESSURE_BAR = 0.0627;

/** Inert gas held by one compartment, as partial pressures in bar. */
export interface TissueLoad {
  readonly n2: number;
  readonly he: number;
}

/** One load per ZH-L16C compartment, in table order. */
export type Tissues = readonly TissueLoad[];

/** Tissues of a diver who has been breathing air at the surface for a long time. */
export function saturatedTissues(surfacePressureBar: number): Tissues {
  const n2 = (surfacePressureBar - WATER_VAPOUR_PRESSURE_BAR) * fN2(AIR);
  return ZHL16C.map(() => ({ n2, he: 0 }));
}

/**
 * A piece of the dive with a constant rate of pressure change: a descent, an
 * ascent, or time at a constant depth (start and end pressures equal).
 */
export interface LoadingSegment {
  readonly startPressureBar: number;
  readonly endPressureBar: number;
  readonly durationMin: number;
  readonly gas: GasMix;
}

/**
 * Tissue loads after a segment, using the Schreiner equation (the Haldane
 * equation when depth is constant).
 */
export function loadTissues(tissues: Tissues, segment: LoadingSegment): Tissues {
  const { startPressureBar, endPressureBar, durationMin, gas } = segment;
  if (durationMin < 0 || !Number.isFinite(durationMin)) {
    throw new RangeError(
      `Segment duration must be a finite, non-negative number, got ${durationMin}`,
    );
  }
  if (durationMin === 0) return tissues;

  const inspiredStart = startPressureBar - WATER_VAPOUR_PRESSURE_BAR;
  const ambientRate = (endPressureBar - startPressureBar) / durationMin;
  const n2Fraction = fN2(gas);

  return tissues.map((load, i) => {
    const compartment = compartmentAt(i);
    return {
      n2: schreiner(
        load.n2,
        inspiredStart * n2Fraction,
        ambientRate * n2Fraction,
        durationMin,
        compartment.n2HalfTime,
      ),
      he: schreiner(
        load.he,
        inspiredStart * gas.fHe,
        ambientRate * gas.fHe,
        durationMin,
        compartment.heHalfTime,
      ),
    };
  });
}

/**
 * Schreiner equation: compartment pressure after t minutes when the inspired
 * pressure starts at pInspired and changes at rate (bar/min).
 */
export function schreiner(
  pTissue: number,
  pInspired: number,
  rate: number,
  t: number,
  halfTime: number,
): number {
  const k = Math.LN2 / halfTime;
  return pInspired + rate * (t - 1 / k) - (pInspired - pTissue - rate / k) * Math.exp(-k * t);
}

export function compartmentAt(index: number): Compartment {
  const compartment = ZHL16C[index];
  if (!compartment) throw new RangeError(`No ZH-L16C compartment ${index + 1}`);
  return compartment;
}

/** Bühlmann a and b for a compartment holding a mix of N₂ and He, weighted by pressure. */
export function coefficients(load: TissueLoad, compartment: Compartment): { a: number; b: number } {
  const total = load.n2 + load.he;
  if (total <= 0) return { a: compartment.n2A, b: compartment.n2B };
  return {
    a: (compartment.n2A * load.n2 + compartment.heA * load.he) / total,
    b: (compartment.n2B * load.n2 + compartment.heB * load.he) / total,
  };
}

/**
 * The lowest ambient pressure a compartment tolerates at a gradient factor
 * (1 = Bühlmann's raw M-value, 0.7 = 70 % of the way from ambient to it).
 */
export function toleratedAmbientPressure(
  load: TissueLoad,
  compartment: Compartment,
  gradientFactor: number,
): number {
  const { a, b } = coefficients(load, compartment);
  const gf = gradientFactor;
  return (load.n2 + load.he - a * gf) / (gf / b - gf + 1);
}

export interface Ceiling {
  /** Highest tolerated ambient pressure over all compartments. */
  readonly pressureBar: number;
  /** Index (0-based) of the compartment that sets it. */
  readonly leadingCompartment: number;
}

export function ceiling(tissues: Tissues, gradientFactor: number): Ceiling {
  let pressureBar = Number.NEGATIVE_INFINITY;
  let leadingCompartment = 0;
  tissues.forEach((load, i) => {
    const tolerated = toleratedAmbientPressure(load, compartmentAt(i), gradientFactor);
    if (tolerated > pressureBar) {
      pressureBar = tolerated;
      leadingCompartment = i;
    }
  });
  return { pressureBar, leadingCompartment };
}

/**
 * Surfacing gradient factor: how close the tissues would be to their raw
 * M-values if the diver surfaced now (0 % = no supersaturation, 100 % = at the
 * M-value). Dive computers show this as "SurfGF".
 */
export function surfacingGradientFactor(tissues: Tissues, surfacePressureBar: number): number {
  let highest = 0;
  tissues.forEach((load, i) => {
    const { a, b } = coefficients(load, compartmentAt(i));
    const mValue = a + surfacePressureBar / b;
    const gf = (load.n2 + load.he - surfacePressureBar) / (mValue - surfacePressureBar);
    highest = Math.max(highest, gf);
  });
  return highest;
}
