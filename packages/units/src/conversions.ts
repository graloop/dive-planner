/**
 * Exact conversion factors between SI-based units (what the engine uses) and the
 * units divers type in. The engine works only in metres, bar, litres and °C;
 * everything else is converted at the edge of the UI with these functions.
 */

/** International foot, exact by definition (1959). */
export const METRES_PER_FOOT = 0.3048;

/** 1 psi = 6894.757293168 Pa, so 1 psi in bar. */
export const BAR_PER_PSI = 0.06894757293168;

/** 1 cubic foot = 0.028316846592 m³, exact. */
export const LITRES_PER_CUBIC_FOOT = 28.316846592;

export type DepthUnit = 'm' | 'ft';
export type PressureUnit = 'bar' | 'psi';
export type VolumeUnit = 'L' | 'cuft';
export type TemperatureUnit = 'C' | 'F';

export function toMetres(value: number, unit: DepthUnit): number {
  return unit === 'm' ? value : value * METRES_PER_FOOT;
}

export function fromMetres(metres: number, unit: DepthUnit): number {
  return unit === 'm' ? metres : metres / METRES_PER_FOOT;
}

export function toBar(value: number, unit: PressureUnit): number {
  return unit === 'bar' ? value : value * BAR_PER_PSI;
}

export function fromBar(bar: number, unit: PressureUnit): number {
  return unit === 'bar' ? bar : bar / BAR_PER_PSI;
}

export function toLitres(value: number, unit: VolumeUnit): number {
  return unit === 'L' ? value : value * LITRES_PER_CUBIC_FOOT;
}

export function fromLitres(litres: number, unit: VolumeUnit): number {
  return unit === 'L' ? litres : litres / LITRES_PER_CUBIC_FOOT;
}

export function toCelsius(value: number, unit: TemperatureUnit): number {
  return unit === 'C' ? value : ((value - 32) * 5) / 9;
}

export function fromCelsius(celsius: number, unit: TemperatureUnit): number {
  return unit === 'C' ? celsius : (celsius * 9) / 5 + 32;
}
