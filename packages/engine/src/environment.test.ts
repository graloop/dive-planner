import { describe, expect, it } from 'vitest';
import {
  barPerMetre,
  createEnvironment,
  depthToPressure,
  pressureToDepth,
  SEA_LEVEL_PRESSURE_BAR,
  surfacePressureAtAltitude,
} from './environment.ts';

describe('surface pressure', () => {
  it('is one standard atmosphere at sea level', () => {
    expect(surfacePressureAtAltitude(0)).toBeCloseTo(SEA_LEVEL_PRESSURE_BAR, 10);
  });

  it('matches the International Standard Atmosphere at altitude', () => {
    // ISA tables: 1000 m → 898.75 hPa, 2000 m → 794.95 hPa, 3000 m → 701.12 hPa.
    expect(surfacePressureAtAltitude(1000)).toBeCloseTo(0.89875, 4);
    expect(surfacePressureAtAltitude(2000)).toBeCloseTo(0.79495, 4);
    expect(surfacePressureAtAltitude(3000)).toBeCloseTo(0.70112, 4);
  });

  it('rejects altitudes outside the model', () => {
    expect(() => surfacePressureAtAltitude(7000)).toThrow(RangeError);
    expect(() => surfacePressureAtAltitude(Number.NaN)).toThrow(RangeError);
  });
});

describe('depth and pressure', () => {
  it('adds about 1 bar per 10 m of sea water', () => {
    const env = createEnvironment();
    expect(barPerMetre(env)).toBeCloseTo(0.101008, 6);
    expect(depthToPressure(10, env)).toBeCloseTo(2.02333, 5);
  });

  it('adds less pressure per metre in fresh water', () => {
    const fresh = createEnvironment({ waterType: 'fresh' });
    const en13319 = createEnvironment({ waterType: 'en13319' });
    const salt = createEnvironment({ waterType: 'salt' });
    expect(barPerMetre(fresh)).toBeCloseTo(0.0980665, 7);
    expect(barPerMetre(fresh)).toBeLessThan(barPerMetre(en13319));
    expect(barPerMetre(en13319)).toBeLessThan(barPerMetre(salt));
  });

  it('round-trips depth to pressure and back', () => {
    const env = createEnvironment({ altitudeM: 1500, waterType: 'fresh' });
    for (const depth of [0, 3.3, 18, 40, 120]) {
      expect(pressureToDepth(depthToPressure(depth, env), env)).toBeCloseTo(depth, 10);
    }
  });

  it('starts from the lower surface pressure at altitude', () => {
    const lake = createEnvironment({ altitudeM: 2000, waterType: 'fresh' });
    expect(depthToPressure(0, lake)).toBeCloseTo(0.79495, 4);
  });
});
