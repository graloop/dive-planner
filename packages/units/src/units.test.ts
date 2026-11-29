import fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import {
  fromBar,
  fromCelsius,
  fromLitres,
  fromMetres,
  toBar,
  toCelsius,
  toLitres,
  toMetres,
} from './conversions.ts';
import {
  formatDepth,
  formatMinutes,
  formatPressure,
  formatRate,
  formatVolume,
  roundTo,
} from './format.ts';
import { IMPERIAL, METRIC, stopIntervalMetres, unitSystemOf } from './preferences.ts';

describe('conversions against published equivalences', () => {
  it('33 ft is 10.0584 m', () => {
    expect(toMetres(33, 'ft')).toBeCloseTo(10.0584, 10);
  });

  it('3000 psi is 206.84 bar and 200 bar is 2900.75 psi', () => {
    expect(toBar(3000, 'psi')).toBeCloseTo(206.8427, 4);
    expect(fromBar(200, 'psi')).toBeCloseTo(2900.755, 3);
  });

  it('an AL80 holds 77.4 cu ft, which is 2191.7 L', () => {
    expect(toLitres(77.4, 'cuft')).toBeCloseTo(2191.72, 2);
  });

  it('converts water temperatures', () => {
    expect(toCelsius(50, 'F')).toBeCloseTo(10, 10);
    expect(fromCelsius(4, 'F')).toBeCloseTo(39.2, 10);
  });

  it('leaves SI values untouched', () => {
    expect(toMetres(18, 'm')).toBe(18);
    expect(toBar(232, 'bar')).toBe(232);
    expect(toLitres(12, 'L')).toBe(12);
    expect(toCelsius(12, 'C')).toBe(12);
  });
});

describe('round trips never drift', () => {
  const value = fc.double({ min: -1e5, max: 1e5, noNaN: true });

  it.each([
    ['depth', (v: number) => fromMetres(toMetres(v, 'ft'), 'ft')],
    ['pressure', (v: number) => fromBar(toBar(v, 'psi'), 'psi')],
    ['volume', (v: number) => fromLitres(toLitres(v, 'cuft'), 'cuft')],
    ['temperature', (v: number) => fromCelsius(toCelsius(v, 'F'), 'F')],
  ])('%s', (_name, roundTrip) => {
    fc.assert(
      fc.property(value, (v) => Math.abs(roundTrip(v) - v) <= 1e-9 * Math.max(1, Math.abs(v))),
    );
  });
});

describe('roundTo', () => {
  it('rounds in the requested direction', () => {
    expect(roundTo(12.2, 1, 'up')).toBe(13);
    expect(roundTo(12.8, 1, 'down')).toBe(12);
    expect(roundTo(12.5, 1)).toBe(13);
    expect(roundTo(2915, 10, 'down')).toBe(2910);
  });

  it('ignores floating-point noise before rounding up or down', () => {
    expect(roundTo(0.1 + 0.2, 0.1, 'up')).toBe(0.3);
    expect(roundTo(3 * 1.1, 1.1, 'down')).toBe(3.3);
  });

  it('passes infinity through', () => {
    expect(roundTo(Number.POSITIVE_INFINITY, 1, 'down')).toBe(Number.POSITIVE_INFINITY);
  });

  it('never rounds the wrong way', () => {
    fc.assert(
      fc.property(fc.double({ min: 0, max: 1e4, noNaN: true }), (v) => {
        return roundTo(v, 1, 'down') <= v + 1e-9 && roundTo(v, 1, 'up') >= v - 1e-9;
      }),
    );
  });
});

describe('formatting', () => {
  it('formats in metric', () => {
    expect(formatDepth(18.4, METRIC)).toBe('18 m');
    expect(formatPressure(51.7, METRIC, 'up')).toBe('52 bar');
    expect(formatVolume(2400.4, METRIC)).toBe('2400 L');
    expect(formatRate(15.2, METRIC)).toBe('15 L/min');
  });

  it('formats in imperial', () => {
    expect(formatDepth(18.288, IMPERIAL)).toBe('60 ft');
    expect(formatPressure(200, IMPERIAL, 'down')).toBe('2900 psi');
    expect(formatVolume(2191.72, IMPERIAL)).toBe('77.4 cu ft');
    expect(formatRate(14.158, IMPERIAL)).toBe('0.5 cu ft/min');
  });

  it('formats minutes, rounding limits down', () => {
    expect(formatMinutes(55.9)).toBe('55 min');
    expect(formatMinutes(Number.POSITIVE_INFINITY)).toBe('unlimited');
  });
});

describe('preferences', () => {
  it('recognises presets and mixed units', () => {
    expect(unitSystemOf(METRIC)).toBe('metric');
    expect(unitSystemOf(IMPERIAL)).toBe('imperial');
    expect(unitSystemOf({ ...METRIC, pressure: 'psi' })).toBe('custom');
  });

  it('uses 3 m stops in metric and 10 ft stops in imperial', () => {
    expect(stopIntervalMetres('m')).toBe(3);
    expect(stopIntervalMetres('ft')).toBeCloseTo(3.048, 10);
  });
});
