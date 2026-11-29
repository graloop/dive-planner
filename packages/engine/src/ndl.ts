import { depthToPressure, type Environment } from './environment.ts';
import type { GasMix } from './gas.ts';
import { ceiling, loadTissues, saturatedTissues, type Tissues } from './tissues.ts';

export interface NoDecoLimit {
  /** Minutes the diver can still stay at this depth; Infinity when the tissues never reach the limit. */
  readonly minutes: number;
  /** Compartment (0-based) that reaches its limit first; null when the limit is unlimited. */
  readonly leadingCompartment: number | null;
}

/** Longest search horizon. After 7 days every ZH-L16C compartment is fully saturated. */
const MAX_SEARCH_MIN = 7 * 24 * 60;
const SCAN_STEP_MIN = 1;
const PRECISION_MIN = 1 / 600; // 0.1 s

/**
 * No-decompression limit: how long the diver can stay at a constant depth
 * before the ceiling, at GF high, rises above the surface. This is the
 * definition dive computers use for the NDL they display.
 *
 * Scans minute by minute for the first time over the limit, then bisects
 * inside that minute, so it stays correct for any gas, including trimix.
 */
export function noDecompressionLimit(
  tissues: Tissues,
  depthPressureBar: number,
  gas: GasMix,
  gfHigh: number,
  surfacePressureBar: number,
): NoDecoLimit {
  const afterMinutes = (t: number) =>
    loadTissues(tissues, {
      startPressureBar: depthPressureBar,
      endPressureBar: depthPressureBar,
      durationMin: t,
      gas,
    });
  const overLimit = (t: number) =>
    ceiling(afterMinutes(t), gfHigh).pressureBar > surfacePressureBar;

  if (overLimit(0)) {
    return { minutes: 0, leadingCompartment: ceiling(tissues, gfHigh).leadingCompartment };
  }

  // Without helium each compartment moves monotonically toward saturation, so if
  // full saturation stays under the limit the whole path does too. Skips a long scan.
  const nitrogenOnly = gas.fHe === 0 && tissues.every((load) => load.he === 0);
  if (nitrogenOnly && !overLimit(MAX_SEARCH_MIN)) {
    return { minutes: Number.POSITIVE_INFINITY, leadingCompartment: null };
  }

  let low = 0;
  let high = SCAN_STEP_MIN;
  while (!overLimit(high)) {
    if (high >= MAX_SEARCH_MIN)
      return { minutes: Number.POSITIVE_INFINITY, leadingCompartment: null };
    low = high;
    high += SCAN_STEP_MIN;
  }
  while (high - low > PRECISION_MIN) {
    const mid = (low + high) / 2;
    if (overLimit(mid)) high = mid;
    else low = mid;
  }
  return {
    minutes: low,
    leadingCompartment: ceiling(afterMinutes(high), gfHigh).leadingCompartment,
  };
}

export interface SquareDive {
  readonly depthM: number;
  readonly gas: GasMix;
  readonly environment: Environment;
  readonly descentRateMPerMin: number;
  readonly gfHigh: number;
  /** Tissues at the start of the descent; a fresh diver at the surface by default. */
  readonly startTissues?: Tissues;
}

export interface MaxBottomTime {
  /** Longest time from leaving the surface to leaving the bottom, in minutes. */
  readonly minutes: number;
  readonly descentMin: number;
  readonly leadingCompartment: number | null;
}

/**
 * The no-decompression limit the way dive tables print it: bottom time
 * counted from leaving the surface, descent included. On very deep dives the
 * limit can be crossed during the descent; the result is then shorter than
 * the descent itself.
 */
export function maxBottomTime(dive: SquareDive): MaxBottomTime {
  const { depthM, gas, environment: env, descentRateMPerMin, gfHigh } = dive;
  const surface = env.surfacePressureBar;
  const start = dive.startTissues ?? saturatedTissues(surface);
  const descentMin = depthM / descentRateMPerMin;
  const descendFor = (t: number) =>
    loadTissues(start, {
      startPressureBar: surface,
      endPressureBar: depthToPressure(descentRateMPerMin * t, env),
      durationMin: t,
      gas,
    });

  const atBottom = noDecompressionLimit(
    descendFor(descentMin),
    depthToPressure(depthM, env),
    gas,
    gfHigh,
    surface,
  );
  if (atBottom.minutes > 0) {
    return {
      minutes: descentMin + atBottom.minutes,
      descentMin,
      leadingCompartment: atBottom.leadingCompartment,
    };
  }

  // Over the limit before reaching the bottom: find when, during the descent.
  const overLimit = (t: number) => ceiling(descendFor(t), gfHigh).pressureBar > surface;
  let low = 0;
  let high = descentMin;
  while (high - low > PRECISION_MIN) {
    const mid = (low + high) / 2;
    if (overLimit(mid)) high = mid;
    else low = mid;
  }
  return {
    minutes: low,
    descentMin,
    leadingCompartment: ceiling(descendFor(high), gfHigh).leadingCompartment,
  };
}
