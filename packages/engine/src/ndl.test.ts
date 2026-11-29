import fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import { createEnvironment, depthToPressure } from './environment.ts';
import { AIR, nitrox } from './gas.ts';
import { maxBottomTime, noDecompressionLimit } from './ndl.ts';
import { ceiling, loadTissues, saturatedTissues } from './tissues.ts';

const sea = createEnvironment();
const square = (depthM: number, gfHigh = 1, overrides = {}) =>
  maxBottomTime({
    depthM,
    gas: AIR,
    environment: sea,
    descentRateMPerMin: 18,
    gfHigh,
    ...overrides,
  });

describe('no-decompression limit', () => {
  it('is unlimited in shallow water', () => {
    expect(square(6).minutes).toBe(Number.POSITIVE_INFINITY);
    expect(square(6).leadingCompartment).toBeNull();
  });

  it('puts the ceiling exactly at the surface at the limit', () => {
    const depth = 30;
    const p = depthToPressure(depth, sea);
    const tissues = saturatedTissues(sea.surfacePressureBar);
    const ndl = noDecompressionLimit(tissues, p, AIR, 1, sea.surfacePressureBar);
    const at = (t: number) =>
      ceiling(
        loadTissues(tissues, { startPressureBar: p, endPressureBar: p, durationMin: t, gas: AIR }),
        1,
      ).pressureBar;
    expect(at(ndl.minutes)).toBeLessThanOrEqual(sea.surfacePressureBar);
    expect(at(ndl.minutes + 0.01)).toBeGreaterThan(sea.surfacePressureBar);
  });

  it('is zero when the diver is already over the limit', () => {
    const p = depthToPressure(30, sea);
    const loaded = loadTissues(saturatedTissues(sea.surfacePressureBar), {
      startPressureBar: p,
      endPressureBar: p,
      durationMin: 60,
      gas: AIR,
    });
    expect(noDecompressionLimit(loaded, p, AIR, 1, sea.surfacePressureBar).minutes).toBe(0);
  });

  it('is limited by faster compartments on deeper dives', () => {
    expect(square(12).leadingCompartment).toBeGreaterThan(square(30).leadingCompartment ?? 0);
  });

  it('crosses the limit during the descent on very deep dives', () => {
    const result = square(100, 1, { descentRateMPerMin: 10 });
    expect(result.minutes).toBeLessThan(result.descentMin);
    expect(result.minutes).toBeGreaterThan(0);
  });
});

describe('invariants', () => {
  const depth = fc.integer({ min: 10, max: 60 });

  it('deeper never gives a longer limit', () => {
    fc.assert(
      fc.property(
        depth,
        fc.integer({ min: 1, max: 20 }),
        (d, extra) => square(d + extra).minutes <= square(d).minutes,
      ),
      { numRuns: 40 },
    );
  });

  it('a lower GF high never gives a longer limit', () => {
    fc.assert(
      fc.property(depth, fc.double({ min: 0.5, max: 0.95, noNaN: true }), (d, gf) => {
        return square(d, gf).minutes <= square(d, gf + 0.05).minutes;
      }),
      { numRuns: 40 },
    );
  });

  it('nitrox never gives a shorter limit than air', () => {
    fc.assert(
      fc.property(fc.integer({ min: 12, max: 33 }), (d) => {
        return square(d, 0.85, { gas: nitrox(32) }).minutes >= square(d, 0.85).minutes;
      }),
      { numRuns: 25 },
    );
  });

  it('altitude never gives a longer limit', () => {
    const lake = createEnvironment({ altitudeM: 1500, waterType: 'fresh' });
    const fresh = createEnvironment({ waterType: 'fresh' });
    for (const d of [12, 18, 24, 30]) {
      expect(square(d, 1, { environment: lake }).minutes).toBeLessThan(
        square(d, 1, { environment: fresh }).minutes,
      );
    }
  });
});
