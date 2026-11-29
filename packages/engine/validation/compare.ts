import { createEnvironment } from '../src/environment.ts';
import { AIR } from '../src/gas.ts';
import { maxBottomTime, type MaxBottomTime } from '../src/ndl.ts';
import {
  CASES,
  depthInMetres,
  DUGONG_VARIANTS,
  sourceById,
  type ReferenceCase,
  type ReferenceSource,
} from './references.ts';

/** GF high settings shown next to every published limit: raw Bühlmann, then two common computer settings. */
export const GF_HIGHS = [1, 0.85, 0.7] as const;
export type GfHigh = (typeof GF_HIGHS)[number];

export interface Comparison {
  readonly reference: ReferenceCase;
  readonly source: ReferenceSource;
  readonly depthM: number;
  /** Our exact limit (descent included) at each GF high, in minutes; Infinity when unlimited. */
  readonly ours: Readonly<Record<GfHigh, number>>;
  /**
   * Same-model sources only: our exact limit put through the source's rounding
   * convention, which must equal the published value.
   */
  readonly oursAsSourceRounds: number | null;
  /** Published limit in minutes; Infinity when the source says "unlimited". */
  readonly published: number;
}

export function compareCase(reference: ReferenceCase): Comparison {
  const source = sourceById(reference.sourceId);
  const variant = reference.variant ? DUGONG_VARIANTS[reference.variant] : undefined;
  const waterType = variant?.waterType ?? source.conditions.waterType;
  const environment = createEnvironment({ waterType });
  const depthM = depthInMetres(reference);
  const run = (gfHigh: number) =>
    maxBottomTime({
      depthM,
      gas: AIR,
      environment,
      descentRateMPerMin: source.conditions.descentRateMPerMin,
      gfHigh,
    });

  const ours = Object.fromEntries(GF_HIGHS.map((gf) => [gf, run(gf).minutes])) as Record<
    GfHigh,
    number
  >;
  const sourceGf = variant?.gfHigh ?? source.conditions.gfHigh;
  const oursAsSourceRounds =
    source.expectation === 'same-model' && sourceGf !== undefined
      ? dugongRounding(run(sourceGf))
      : null;

  return {
    reference,
    source,
    depthM,
    ours,
    oursAsSourceRounds,
    published: reference.limitMin ?? Number.POSITIVE_INFINITY,
  };
}

export function compareAll(): Comparison[] {
  return CASES.map(compareCase);
}

/**
 * Dugong checks the ceiling at whole minutes of runtime during the descent,
 * then every whole minute spent at the bottom, and reports one minute less
 * than the first check that is over the limit (floored). Applied to our exact
 * crossing time, this reproduces what Dugong prints.
 */
export function dugongRounding(exact: MaxBottomTime): number {
  const crossing = exact.minutes;
  if (!Number.isFinite(crossing)) return crossing;
  const descent = exact.descentMin;

  const firstWholeMinuteOver = Math.floor(crossing) + 1;
  const firstCheckOver =
    firstWholeMinuteOver <= descent
      ? firstWholeMinuteOver
      : crossing < descent
        ? descent
        : descent + Math.floor(crossing - descent) + 1;
  return Math.floor(firstCheckOver + 1e-9) - 1;
}

export function formatLimit(minutes: number, digits = 0): string {
  return Number.isFinite(minutes) ? minutes.toFixed(digits) : 'unlimited';
}
