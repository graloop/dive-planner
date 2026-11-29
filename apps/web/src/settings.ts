import type { WaterType } from '@dive-planner/engine';
import { IMPERIAL, METRIC, type UnitPreferences } from '@dive-planner/units';

/**
 * Everything the diver sets once and reuses. Stored values are SI (metres,
 * bar, litres); units only change what is displayed.
 */
export interface Settings {
  readonly units: UnitPreferences;
  readonly waterType: WaterType;
  readonly altitudeM: number;
  readonly gfLow: number;
  readonly gfHigh: number;
  readonly descentRateMPerMin: number;
  readonly ascentRateMPerMin: number;
  readonly safetyStop: boolean;
  readonly safetyStopDepthM: number;
  readonly safetyStopMin: number;
  readonly maxPpO2: number;
  readonly stressFactor: number;
  readonly teamSize: number;
  readonly problemSolvingMin: number;
}

export const DEFAULT_SETTINGS: Settings = {
  units: METRIC,
  waterType: 'salt',
  altitudeM: 0,
  gfLow: 0.4,
  gfHigh: 0.85,
  descentRateMPerMin: 18,
  ascentRateMPerMin: 9,
  safetyStop: true,
  safetyStopDepthM: 5,
  safetyStopMin: 3,
  maxPpO2: 1.4,
  stressFactor: 1.5,
  teamSize: 2,
  problemSolvingMin: 1,
};

/** Imperial divers expect round imperial defaults, not converted metric ones. */
export const IMPERIAL_ROUNDED: Partial<Settings> = {
  descentRateMPerMin: 60 * 0.3048,
  ascentRateMPerMin: 30 * 0.3048,
  safetyStopDepthM: 15 * 0.3048,
};

export function withUnitSystem(settings: Settings, system: 'metric' | 'imperial'): Settings {
  if (system === 'metric') {
    return {
      ...settings,
      units: METRIC,
      descentRateMPerMin: DEFAULT_SETTINGS.descentRateMPerMin,
      ascentRateMPerMin: DEFAULT_SETTINGS.ascentRateMPerMin,
      safetyStopDepthM: DEFAULT_SETTINGS.safetyStopDepthM,
    };
  }
  return { ...settings, ...IMPERIAL_ROUNDED, units: IMPERIAL };
}

const STORAGE_KEY = 'dive-planner.settings.v1';

/** Reads saved settings, falling back to defaults for anything missing or unreadable. */
export function loadSettings(): Settings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    const parsed = JSON.parse(raw) as Partial<Settings>;
    return {
      ...DEFAULT_SETTINGS,
      ...parsed,
      units: { ...DEFAULT_SETTINGS.units, ...parsed.units },
    };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

export function saveSettings(settings: Settings): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  } catch {
    // Private mode or blocked storage: settings last for this visit only.
  }
}
