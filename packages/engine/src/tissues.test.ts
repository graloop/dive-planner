import fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import { createEnvironment, depthToPressure } from './environment.ts';
import { AIR, nitrox } from './gas.ts';
import {
  ceiling,
  coefficients,
  loadTissues,
  saturatedTissues,
  schreiner,
  surfacingGradientFactor,
  toleratedAmbientPressure,
  WATER_VAPOUR_PRESSURE_BAR,
} from './tissues.ts';
import { ZHL16C } from './zhl16c.ts';

const env = createEnvironment();
const surface = env.surfacePressureBar;

describe('ZH-L16C table', () => {
  it('has 16 compartments with increasing half-times', () => {
    expect(ZHL16C).toHaveLength(16);
    for (let i = 1; i < ZHL16C.length; i++) {
      expect(ZHL16C[i]!.n2HalfTime).toBeGreaterThan(ZHL16C[i - 1]!.n2HalfTime);
      expect(ZHL16C[i]!.heHalfTime).toBeGreaterThan(ZHL16C[i - 1]!.heHalfTime);
    }
  });

  it('uses helium half-times 2.65 times shorter than nitrogen', () => {
    for (const c of ZHL16C) expect(c.n2HalfTime / c.heHalfTime).toBeCloseTo(2.65, 1);
  });
});

describe('Schreiner equation', () => {
  it('reaches half the gradient after one half-time at constant depth', () => {
    expect(schreiner(1, 3, 0, 5, 5)).toBeCloseTo(2, 10);
    expect(schreiner(1, 3, 0, 10, 5)).toBeCloseTo(2.5, 10);
  });

  it('matches a numerical solution of the gas-uptake equation on a descent', () => {
    // dP/dt = k (P_inspired(t) − P), integrated with tiny steps (independent of the closed form).
    // 0 → 30 m sea water in 1.5 min on air, compartment 1 (5 min).
    const p0 = (surface - WATER_VAPOUR_PRESSURE_BAR) * 0.791;
    const rate = ((depthToPressure(30, env) - surface) / 1.5) * 0.791;
    const k = Math.LN2 / 5;
    const steps = 200_000;
    const dt = 1.5 / steps;
    let p = p0;
    for (let i = 0; i < steps; i++) p += k * (p0 + rate * (i + 0.5) * dt - p) * dt;
    expect(schreiner(p0, p0, rate, 1.5, 5)).toBeCloseTo(p, 6);
  });

  it('gives the same result in one step or many', () => {
    const segment = {
      startPressureBar: surface,
      endPressureBar: depthToPressure(40, env),
      durationMin: 2,
      gas: AIR,
    };
    const once = loadTissues(saturatedTissues(surface), segment);
    let stepped = saturatedTissues(surface);
    for (let i = 0; i < 8; i++) {
      const from = surface + ((segment.endPressureBar - surface) * i) / 8;
      const to = surface + ((segment.endPressureBar - surface) * (i + 1)) / 8;
      stepped = loadTissues(stepped, {
        ...segment,
        startPressureBar: from,
        endPressureBar: to,
        durationMin: 0.25,
      });
    }
    once.forEach((load, i) => expect(stepped[i]!.n2).toBeCloseTo(load.n2, 10));
  });
});

describe('tissue loading', () => {
  it('starts every compartment at surface equilibrium', () => {
    for (const load of saturatedTissues(surface)) {
      expect(load.n2).toBeCloseTo((surface - WATER_VAPOUR_PRESSURE_BAR) * 0.791, 10);
      expect(load.he).toBe(0);
    }
  });

  it('never loads past the inspired pressure', () => {
    fc.assert(
      fc.property(
        fc.double({ min: 1, max: 60, noNaN: true }),
        fc.double({ min: 0.1, max: 600, noNaN: true }),
        (depth, minutes) => {
          const p = depthToPressure(depth, env);
          const tissues = loadTissues(saturatedTissues(surface), {
            startPressureBar: p,
            endPressureBar: p,
            durationMin: minutes,
            gas: AIR,
          });
          const inspired = (p - WATER_VAPOUR_PRESSURE_BAR) * 0.791;
          return tissues.every(
            (t) => t.n2 <= inspired + 1e-12 && t.n2 >= saturatedTissues(surface)[0]!.n2 - 1e-12,
          );
        },
      ),
    );
  });

  it('loads less nitrogen on nitrox than on air', () => {
    const at = (gas: typeof AIR) =>
      loadTissues(saturatedTissues(surface), {
        startPressureBar: depthToPressure(25, env),
        endPressureBar: depthToPressure(25, env),
        durationMin: 30,
        gas,
      });
    const air = at(AIR);
    const ean32 = at(nitrox(32));
    air.forEach((load, i) => expect(ean32[i]!.n2).toBeLessThan(load.n2));
  });

  it('rejects negative durations', () => {
    expect(() =>
      loadTissues(saturatedTissues(surface), {
        startPressureBar: 1,
        endPressureBar: 1,
        durationMin: -1,
        gas: AIR,
      }),
    ).toThrow(RangeError);
  });
});

describe('ceilings and gradient factors', () => {
  it('weights a and b by the inert gas in the tissue', () => {
    const c = ZHL16C[0]!;
    expect(coefficients({ n2: 1, he: 0 }, c)).toEqual({ a: c.n2A, b: c.n2B });
    expect(coefficients({ n2: 0, he: 1 }, c)).toEqual({ a: c.heA, b: c.heB });
    const half = coefficients({ n2: 1, he: 1 }, c);
    expect(half.a).toBeCloseTo((c.n2A + c.heA) / 2, 12);
  });

  it('reduces to Bühlmann (P − a) × b at GF 100 %', () => {
    const c = ZHL16C[4]!;
    const load = { n2: 2.5, he: 0 };
    expect(toleratedAmbientPressure(load, c, 1)).toBeCloseTo((2.5 - c.n2A) * c.n2B, 12);
  });

  it('tolerates only ambient pressure at GF 0 %', () => {
    expect(toleratedAmbientPressure({ n2: 2.5, he: 0 }, ZHL16C[4]!, 1e-9)).toBeCloseTo(2.5, 6);
  });

  it('gives a deeper ceiling at a lower gradient factor', () => {
    fc.assert(
      fc.property(
        fc.double({ min: 0.8, max: 5, noNaN: true }),
        fc.double({ min: 0.1, max: 0.95, noNaN: true }),
        (pTissue, gf) => {
          const load = { n2: pTissue, he: 0 };
          return ZHL16C.every(
            (c) =>
              toleratedAmbientPressure(load, c, gf) >=
              toleratedAmbientPressure(load, c, gf + 0.05) - 1e-12,
          );
        },
      ),
    );
  });

  it('has no ceiling for a diver who never left the surface', () => {
    const tissues = saturatedTissues(surface);
    expect(ceiling(tissues, 1).pressureBar).toBeLessThan(surface);
    expect(surfacingGradientFactor(tissues, surface)).toBe(0);
  });
});
