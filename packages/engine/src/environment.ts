/**
 * The water and air around the diver: how depth turns into pressure.
 * All depths are metres, all pressures bar (absolute).
 */

export const STANDARD_GRAVITY = 9.80665; // m/s²
export const SEA_LEVEL_PRESSURE_BAR = 1.01325;

/**
 * Water density options. EN 13319 (1020 kg/m³) is the default many dive computers
 * use to convert pressure to a displayed depth.
 */
export type WaterType = 'salt' | 'en13319' | 'fresh';

export const WATER_DENSITY_KG_M3: Readonly<Record<WaterType, number>> = {
  salt: 1030,
  en13319: 1020,
  fresh: 1000,
};

export interface Environment {
  /** Absolute air pressure at the water surface. */
  readonly surfacePressureBar: number;
  readonly waterType: WaterType;
}

export interface EnvironmentInput {
  readonly altitudeM?: number;
  readonly waterType?: WaterType;
}

export function createEnvironment({
  altitudeM = 0,
  waterType = 'salt',
}: EnvironmentInput = {}): Environment {
  return { surfacePressureBar: surfacePressureAtAltitude(altitudeM), waterType };
}

// International Standard Atmosphere, troposphere (valid below 11 km).
const ISA_TEMPERATURE_K = 288.15;
const ISA_LAPSE_RATE_K_PER_M = 0.0065;
const MOLAR_MASS_AIR = 0.0289644; // kg/mol
const GAS_CONSTANT = 8.3144598; // J/(mol·K)

/** Barometric formula: air pressure at an altitude above sea level. */
export function surfacePressureAtAltitude(altitudeM: number): number {
  if (!Number.isFinite(altitudeM) || altitudeM < -500 || altitudeM > 6000) {
    throw new RangeError(`Altitude must be between -500 and 6000 m, got ${altitudeM}`);
  }
  const exponent = (STANDARD_GRAVITY * MOLAR_MASS_AIR) / (GAS_CONSTANT * ISA_LAPSE_RATE_K_PER_M);
  const ratio = 1 - (ISA_LAPSE_RATE_K_PER_M * altitudeM) / ISA_TEMPERATURE_K;
  return SEA_LEVEL_PRESSURE_BAR * Math.pow(ratio, exponent);
}

/** Pressure added by one metre of water, in bar. */
export function barPerMetre(env: Environment): number {
  return (WATER_DENSITY_KG_M3[env.waterType] * STANDARD_GRAVITY) / 100_000;
}

/** Absolute pressure at a depth. */
export function depthToPressure(depthM: number, env: Environment): number {
  return env.surfacePressureBar + depthM * barPerMetre(env);
}

/** Depth at an absolute pressure; negative when the pressure is below the surface's. */
export function pressureToDepth(pressureBar: number, env: Environment): number {
  return (pressureBar - env.surfacePressureBar) / barPerMetre(env);
}
