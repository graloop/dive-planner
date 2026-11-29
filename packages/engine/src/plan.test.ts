import { describe, expect, it } from 'vitest';
import { metricCylinder, imperialCylinder } from './cylinders.ts';
import { createEnvironment, depthToPressure } from './environment.ts';
import { AIR, nitrox } from './gas.ts';
import { planNoDecoDive, startingGasL, type NoDecoPlanInput } from './plan.ts';

const base: NoDecoPlanInput = {
  depthM: 18,
  bottomTimeMin: 35,
  gas: AIR,
  cylinder: metricCylinder('12 L', 12, 232),
  startPressureBar: 220,
  breathing: { workingLpm: 15, relaxedLpm: 12 },
  environment: createEnvironment(),
  gradientFactors: { low: 0.4, high: 0.85 },
  descentRateMPerMin: 18,
  ascentRateMPerMin: 9,
  safetyStop: { depthM: 5, durationMin: 3 },
  reserve: { stressFactor: 1.5, teamSize: 2, problemSolvingMin: 1 },
  maxPpO2: 1.4,
};
const plan = (overrides: Partial<NoDecoPlanInput> = {}) =>
  planNoDecoDive({ ...base, ...overrides });

describe('profile', () => {
  it('builds descent, bottom, ascent, safety stop and final ascent', () => {
    const p = plan();
    expect(p.segments.map((s) => s.phase)).toEqual([
      'descent',
      'bottom',
      'ascent',
      'safety-stop',
      'ascent',
    ]);
    expect(p.segments[0]!.durationMin).toBeCloseTo(1, 10);
    expect(p.segments[1]!.durationMin).toBeCloseTo(34, 10);
    // 35 + 13 m / 9 + 3 + 5 m / 9
    expect(p.runtimeMin).toBeCloseTo(35 + 13 / 9 + 3 + 5 / 9, 10);
  });

  it('skips the safety stop when there is none', () => {
    const p = plan({ safetyStop: null });
    expect(p.segments.map((s) => s.phase)).toEqual(['descent', 'bottom', 'ascent']);
  });

  it('samples every 10 seconds from the surface back to the surface', () => {
    const p = plan();
    expect(p.samples[0]).toMatchObject({ timeMin: 0, depthM: 0 });
    expect(p.samples.at(-1)!.depthM).toBeCloseTo(0, 10);
    expect(p.samples.at(-1)!.timeMin).toBeCloseTo(p.runtimeMin, 10);
  });
});

describe('no-decompression status', () => {
  it('is within the limit with time to spare', () => {
    const p = plan();
    expect(p.withinNoDecoLimit).toBe(true);
    expect(p.decompressionRequired).toBe(false);
    expect(p.maxBottomTimeMin).toBeGreaterThan(35);
    expect(p.warnings.map((w) => w.code)).not.toContain('beyond-no-deco-limit');
  });

  it('flags a bottom time past the limit', () => {
    const p = plan({ bottomTimeMin: 80 });
    expect(p.withinNoDecoLimit).toBe(false);
    expect(p.decompressionRequired).toBe(true);
    expect(p.warnings[0]).toMatchObject({ code: 'beyond-no-deco-limit', severity: 'danger' });
  });

  it('reports the limiting compartment as 1 to 16', () => {
    expect(plan().leadingCompartment).toBeGreaterThanOrEqual(1);
    expect(plan().leadingCompartment).toBeLessThanOrEqual(16);
  });

  it('stays at or under GF high when surfacing within the limit', () => {
    const p = plan({ bottomTimeMin: Math.floor(plan().maxBottomTimeMin), safetyStop: null });
    expect(p.maxSurfacingGf).toBeLessThanOrEqual(0.85 + 1e-6);
  });
});

describe('gas', () => {
  it('matches a hand calculation', () => {
    const env = base.environment;
    const p18 = depthToPressure(18, env);
    const p5 = depthToPressure(5, env);
    const avg = (a: number, b: number) => (depthToPressure(a, env) + depthToPressure(b, env)) / 2;
    const expected =
      15 * avg(0, 18) * 1 +
      15 * p18 * 34 +
      15 * avg(18, 5) * (13 / 9) +
      12 * p5 * 3 +
      15 * avg(5, 0) * (5 / 9);
    const p = plan();
    expect(p.gas.usedL).toBeCloseTo(expected, 6);
    expect(p.gas.endPressureBar).toBeCloseTo(220 - expected / 12, 6);
    expect(p.segments.reduce((sum, s) => sum + s.gasUsedL, 0)).toBeCloseTo(expected, 6);
  });

  it('computes minimum gas for two divers sharing at the stressed rate', () => {
    const env = base.environment;
    const avg = (a: number, b: number) => (depthToPressure(a, env) + depthToPressure(b, env)) / 2;
    const team = 15 * 1.5 * 2;
    const expected =
      team *
      (depthToPressure(18, env) * 1 +
        avg(18, 5) * (13 / 9) +
        depthToPressure(5, env) * 3 +
        avg(5, 0) * (5 / 9));
    const p = plan();
    expect(p.gas.minimumGasL).toBeCloseTo(expected, 6);
    expect(p.gas.minimumGasBar).toBeCloseTo(expected / 12, 6);
  });

  it('warns when the reserve is breached and when gas runs out', () => {
    expect(plan({ startPressureBar: 160 }).warnings.map((w) => w.code)).toContain(
      'reserve-breached',
    );
    expect(plan({ startPressureBar: 100 }).warnings.map((w) => w.code)).toContain('out-of-gas');
  });

  it('works with an imperial cylinder', () => {
    const al80 = imperialCylinder('AL80', 77.4, 3000);
    expect(startingGasL({ cylinder: al80, startPressureBar: al80.workingPressureBar })).toBeCloseTo(
      2191.7,
      1,
    );
    expect(
      plan({ cylinder: al80, startPressureBar: al80.workingPressureBar }).gas.endPressureBar,
    ).toBeGreaterThan(0);
  });
});

describe('warnings', () => {
  const codes = (overrides: Partial<NoDecoPlanInput>) =>
    plan(overrides).warnings.map((w) => w.code);

  it('warns about ppO2 above the limit and the critical 1.6', () => {
    expect(codes({ gas: nitrox(32), depthM: 36, bottomTimeMin: 10 })).toContain('ppo2-above-limit');
    expect(codes({ gas: nitrox(36), depthM: 40, bottomTimeMin: 8 })).toContain('ppo2-critical');
  });

  it('warns past 40 m on air and about narcosis past 30 m', () => {
    const deep = codes({ depthM: 45, bottomTimeMin: 6 });
    expect(deep).toContain('deeper-than-recreational-air-limit');
    expect(deep).toContain('narcosis');
  });

  it('warns about unusual breathing rates and fast ascents', () => {
    expect(codes({ breathing: { workingLpm: 45, relaxedLpm: 12 } })).toContain(
      'breathing-rate-unusual',
    );
    expect(codes({ ascentRateMPerMin: 18 })).toContain('fast-ascent');
  });

  it('gives a clean plan no warnings', () => {
    expect(plan().warnings).toEqual([]);
  });
});

describe('input validation', () => {
  it.each<[string, Partial<NoDecoPlanInput>]>([
    ['zero depth', { depthM: 0 }],
    ['bottom time shorter than the descent', { depthM: 30, bottomTimeMin: 1 }],
    ['inverted gradient factors', { gradientFactors: { low: 0.9, high: 0.7 } }],
    ['negative breathing rate', { breathing: { workingLpm: -1, relaxedLpm: 15 } }],
    ['fractional team', { reserve: { stressFactor: 1.5, teamSize: 1.5, problemSolvingMin: 1 } }],
  ])('rejects %s', (_name, overrides) => {
    expect(() => plan(overrides)).toThrow(RangeError);
  });
});
