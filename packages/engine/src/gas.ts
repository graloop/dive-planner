import { depthToPressure, pressureToDepth, type Environment } from './environment.ts';

/** A breathing gas as fractions of oxygen and helium; the rest is nitrogen. */
export interface GasMix {
  readonly fO2: number;
  readonly fHe: number;
}

/**
 * Air as dive planners model it: 20.9 % oxygen, with argon and trace gases
 * counted as nitrogen (79.1 %). Bühlmann implementations use the same convention.
 */
export const AIR: GasMix = { fO2: 0.209, fHe: 0 };

export function nitrox(percentO2: number): GasMix {
  return validateGas({ fO2: percentO2 / 100, fHe: 0 });
}

export function fN2(gas: GasMix): number {
  return 1 - gas.fO2 - gas.fHe;
}

export function validateGas(gas: GasMix): GasMix {
  const { fO2, fHe } = gas;
  if (!(fO2 > 0 && fO2 <= 1) || !(fHe >= 0 && fHe < 1) || fO2 + fHe > 1 + 1e-9) {
    throw new RangeError(`Invalid gas: O2 ${fO2}, He ${fHe}`);
  }
  return gas;
}

/** Display name: "Air", "EAN32", "Oxygen" or "Tx 18/45". */
export function gasName(gas: GasMix): string {
  const o2 = Math.round(gas.fO2 * 100);
  const he = Math.round(gas.fHe * 100);
  if (he > 0) return `Tx ${o2}/${he}`;
  if (o2 === 21) return 'Air';
  if (o2 === 100) return 'Oxygen';
  return `EAN${o2}`;
}

export function ppO2(gas: GasMix, ambientPressureBar: number): number {
  return gas.fO2 * ambientPressureBar;
}

/** Maximum operating depth: the deepest point where ppO₂ stays at or below the limit. */
export function maximumOperatingDepth(gas: GasMix, maxPpO2: number, env: Environment): number {
  return pressureToDepth(maxPpO2 / gas.fO2, env);
}

/**
 * Equivalent narcotic depth, counting oxygen as narcotic as nitrogen (the common
 * convention; agencies differ). Equal to the actual depth for air.
 */
export function equivalentNarcoticDepth(gas: GasMix, depthM: number, env: Environment): number {
  const narcoticFraction = 1 - gas.fHe;
  return pressureToDepth(depthToPressure(depthM, env) * narcoticFraction, env);
}
