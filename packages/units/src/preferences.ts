import type { DepthUnit, PressureUnit, TemperatureUnit, VolumeUnit } from './conversions.ts';

/**
 * The units a diver sees. Each quantity can be set on its own, so a diver can mix
 * them (metres with psi is common in North America).
 */
export interface UnitPreferences {
  readonly depth: DepthUnit;
  readonly pressure: PressureUnit;
  readonly volume: VolumeUnit;
  readonly temperature: TemperatureUnit;
}

export const METRIC: UnitPreferences = {
  depth: 'm',
  pressure: 'bar',
  volume: 'L',
  temperature: 'C',
};

export const IMPERIAL: UnitPreferences = {
  depth: 'ft',
  pressure: 'psi',
  volume: 'cuft',
  temperature: 'F',
};

export type UnitSystem = 'metric' | 'imperial' | 'custom';

/** Names the preset the preferences match, or 'custom' when units are mixed. */
export function unitSystemOf(prefs: UnitPreferences): UnitSystem {
  if (sameUnits(prefs, METRIC)) return 'metric';
  if (sameUnits(prefs, IMPERIAL)) return 'imperial';
  return 'custom';
}

function sameUnits(a: UnitPreferences, b: UnitPreferences): boolean {
  return (
    a.depth === b.depth &&
    a.pressure === b.pressure &&
    a.volume === b.volume &&
    a.temperature === b.temperature
  );
}

/**
 * Spacing between decompression and safety stops, in metres, for the depth unit
 * in use: 3 m stops in metric, 10 ft stops in imperial (10 ft is 3.048 m, not 3 m).
 */
export function stopIntervalMetres(depth: DepthUnit): number {
  return depth === 'm' ? 3 : 10 * 0.3048;
}
