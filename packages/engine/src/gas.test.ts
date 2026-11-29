import { describe, expect, it } from 'vitest';
import { createEnvironment } from './environment.ts';
import {
  AIR,
  equivalentNarcoticDepth,
  fN2,
  gasName,
  maximumOperatingDepth,
  nitrox,
  ppO2,
  validateGas,
} from './gas.ts';

const sea = createEnvironment();

describe('gas mixes', () => {
  it('treats air as 20.9 % O2 and 79.1 % N2', () => {
    expect(fN2(AIR)).toBeCloseTo(0.791, 10);
  });

  it('names common gases', () => {
    expect(gasName(AIR)).toBe('Air');
    expect(gasName(nitrox(32))).toBe('EAN32');
    expect(gasName(nitrox(100))).toBe('Oxygen');
    expect(gasName({ fO2: 0.18, fHe: 0.45 })).toBe('Tx 18/45');
  });

  it('rejects impossible mixes', () => {
    expect(() => validateGas({ fO2: 0, fHe: 0 })).toThrow(RangeError);
    expect(() => validateGas({ fO2: 0.5, fHe: 0.6 })).toThrow(RangeError);
    expect(() => validateGas({ fO2: 0.21, fHe: -0.1 })).toThrow(RangeError);
    expect(() => nitrox(101)).toThrow(RangeError);
  });
});

describe('oxygen limits', () => {
  it('computes ppO2', () => {
    expect(ppO2(nitrox(32), 4.0)).toBeCloseTo(1.28, 10);
  });

  it('gives the textbook MODs in sea water', () => {
    // Textbook values use 10 m per bar; real sea water gives slightly less depth.
    expect(maximumOperatingDepth(nitrox(32), 1.4, sea)).toBeCloseTo(33.3, 0);
    expect(maximumOperatingDepth(nitrox(36), 1.4, sea)).toBeCloseTo(28.5, 0);
    expect(maximumOperatingDepth(AIR, 1.4, sea)).toBeCloseTo(56.3, 0);
    expect(maximumOperatingDepth(nitrox(100), 1.6, sea)).toBeCloseTo(5.8, 1);
  });
});

describe('narcosis', () => {
  it('equals the real depth for any helium-free gas', () => {
    expect(equivalentNarcoticDepth(AIR, 40, sea)).toBeCloseTo(40, 10);
    expect(equivalentNarcoticDepth(nitrox(32), 30, sea)).toBeCloseTo(30, 10);
  });

  it('is shallower with helium', () => {
    // Tx 18/45 at 60 m: 7.07 bar × 0.55 = 3.89 bar → about 28.5 m.
    expect(equivalentNarcoticDepth({ fO2: 0.18, fHe: 0.45 }, 60, sea)).toBeCloseTo(28.5, 0);
  });
});
