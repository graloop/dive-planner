import {
  fromBar,
  fromCelsius,
  fromLitres,
  fromMetres,
  type DepthUnit,
  type PressureUnit,
  type TemperatureUnit,
  type VolumeUnit,
} from './conversions.ts';
import type { UnitPreferences } from './preferences.ts';

/**
 * How a value is rounded for display. Safety-relevant numbers are never rounded
 * in the diver's favour: gas you have rounds down, gas you need rounds up, and
 * a time limit rounds down.
 */
export type Rounding = 'nearest' | 'up' | 'down';

export function roundTo(value: number, step: number, rounding: Rounding = 'nearest'): number {
  if (!Number.isFinite(value)) return value;
  // Divide first and fix float noise (e.g. 2.0000000000000004) before rounding up or down.
  const scaled = Number((value / step).toPrecision(12));
  const rounded =
    rounding === 'up'
      ? Math.ceil(scaled)
      : rounding === 'down'
        ? Math.floor(scaled)
        : Math.round(scaled);
  return Number((rounded * step).toPrecision(12));
}

export const UNIT_LABELS: Record<DepthUnit | PressureUnit | VolumeUnit | TemperatureUnit, string> =
  {
    m: 'm',
    ft: 'ft',
    bar: 'bar',
    psi: 'psi',
    L: 'L',
    cuft: 'cu ft',
    C: '°C',
    F: '°F',
  };

/** Display step per unit: what a diver would write on a slate. */
const DEPTH_STEP: Record<DepthUnit, number> = { m: 1, ft: 1 };
const PRESSURE_STEP: Record<PressureUnit, number> = { bar: 1, psi: 10 };
const VOLUME_STEP: Record<VolumeUnit, number> = { L: 1, cuft: 0.1 };

export function displayDepth(
  metres: number,
  prefs: UnitPreferences,
  rounding: Rounding = 'nearest',
) {
  return roundTo(fromMetres(metres, prefs.depth), DEPTH_STEP[prefs.depth], rounding);
}

export function displayPressure(
  bar: number,
  prefs: UnitPreferences,
  rounding: Rounding = 'nearest',
) {
  return roundTo(fromBar(bar, prefs.pressure), PRESSURE_STEP[prefs.pressure], rounding);
}

export function displayVolume(
  litres: number,
  prefs: UnitPreferences,
  rounding: Rounding = 'nearest',
) {
  return roundTo(fromLitres(litres, prefs.volume), VOLUME_STEP[prefs.volume], rounding);
}

export function displayTemperature(celsius: number, prefs: UnitPreferences) {
  return roundTo(fromCelsius(celsius, prefs.temperature), 1);
}

export function formatDepth(
  metres: number,
  prefs: UnitPreferences,
  rounding: Rounding = 'nearest',
) {
  return `${displayDepth(metres, prefs, rounding)} ${UNIT_LABELS[prefs.depth]}`;
}

export function formatPressure(
  bar: number,
  prefs: UnitPreferences,
  rounding: Rounding = 'nearest',
) {
  return `${displayPressure(bar, prefs, rounding)} ${UNIT_LABELS[prefs.pressure]}`;
}

export function formatVolume(
  litres: number,
  prefs: UnitPreferences,
  rounding: Rounding = 'nearest',
) {
  return `${displayVolume(litres, prefs, rounding)} ${UNIT_LABELS[prefs.volume]}`;
}

/** Breathing rate (SAC/RMV) as surface volume per minute, e.g. "15 L/min". */
export function formatRate(litresPerMinute: number, prefs: UnitPreferences) {
  const step = prefs.volume === 'L' ? 0.5 : 0.01;
  return `${roundTo(fromLitres(litresPerMinute, prefs.volume), step)} ${UNIT_LABELS[prefs.volume]}/min`;
}

export function formatTemperature(celsius: number, prefs: UnitPreferences) {
  return `${displayTemperature(celsius, prefs)} ${UNIT_LABELS[prefs.temperature]}`;
}

/** Minutes as a slate shows them: whole minutes, or "unlimited". */
export function formatMinutes(minutes: number, rounding: Rounding = 'down'): string {
  if (minutes === Number.POSITIVE_INFINITY) return 'unlimited';
  return `${roundTo(minutes, 1, rounding)} min`;
}
