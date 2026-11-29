/**
 * Published no-decompression limits used to validate the engine.
 *
 * Every number here was copied from the source page linked next to it on the
 * retrieval date. Do not add values from memory: if a value cannot be traced to
 * a page, it does not belong in this file.
 */
import type { WaterType } from '../src/environment.ts';

/**
 * How our engine's output is expected to relate to a source.
 *
 * - `same-model`: the source runs Bühlmann ZH-L16C too. After applying the
 *   source's own rounding convention, our numbers must match exactly.
 * - `other-model`: a different decompression model. The numbers will differ;
 *   the comparison is reported, and only the documented relation is asserted.
 */
export type Expectation = 'same-model' | 'other-model';

export interface ReferenceSource {
  readonly id: string;
  readonly title: string;
  readonly publisher: string;
  readonly url: string;
  /** Date the values were copied from the page. */
  readonly retrieved: string;
  readonly model: string;
  readonly expectation: Expectation;
  /** Conditions the source assumes, used when running our engine for comparison. */
  readonly conditions: {
    readonly waterType: WaterType;
    /** Descent rate the source assumes, metres per minute. */
    readonly descentRateMPerMin: number;
    /** GF high the source's limits correspond to (same-model sources only). */
    readonly gfHigh?: number;
  };
  readonly notes: string;
}

export interface ReferenceCase {
  readonly sourceId: string;
  /** Depth as printed in the source. */
  readonly depth: number;
  readonly depthUnit: 'm' | 'ft';
  /** Limit as printed, in minutes; null when the source says "unlimited". */
  readonly limitMin: number | null;
  /** Table or variant inside the source, when it has several. */
  readonly variant?: string;
}

const RETRIEVED = '2026-10-18';
const FEET = 0.3048;

export const SOURCES: readonly ReferenceSource[] = [
  {
    id: 'usn-rev7',
    title: 'U.S. Navy Diving Manual, Revision 7, Table 9-7: No-Decompression Limits for Air Dives',
    publisher: 'Naval Sea Systems Command (NAVSEA)',
    url: 'https://www.divetable.info/workshop/USN_Rev7_Tables.pdf',
    retrieved: RETRIEVED,
    model: 'Thalmann VVal-18 (exponential-linear), U.S. Navy 2008 air tables',
    expectation: 'other-model',
    conditions: { waterType: 'salt', descentRateMPerMin: 75 * FEET },
    notes:
      'Depth in feet of sea water. Bottom time runs from leaving the surface to leaving the bottom; ' +
      'the manual caps descent at 75 fsw/min. The Navy model is more permissive than Bühlmann from ' +
      'about 45 to 140 fsw and more conservative in very shallow water.',
  },
  {
    id: 'usn-1973-cfr',
    title: '46 CFR Part 197, Subpart C, Appendix A: Air No-Decompression Limits',
    publisher:
      'U.S. Code of Federal Regulations (from the U.S. Navy Diving Manual, 1 September 1973)',
    url: 'https://www.law.cornell.edu/cfr/text/46/appendix-A_to_part_197',
    retrieved: RETRIEVED,
    model: 'Haldanian, U.S. Navy 1956 standard air tables',
    expectation: 'other-model',
    conditions: { waterType: 'salt', descentRateMPerMin: 60 * FEET },
    notes:
      'The older Navy limits still written into U.S. commercial-diving regulations. Known to be ' +
      'permissive at depth; included to show how far tables have moved.',
  },
  {
    id: 'huggins-1992',
    title: 'No-stop limits at 100 fsw across published tables (Huggins, 1992)',
    publisher:
      'K. E. Huggins, "Dynamics of Decompression Workshop", University of Michigan, via Wikipedia',
    url: 'https://en.wikipedia.org/wiki/Decompression_tables',
    retrieved: RETRIEVED,
    model: 'Several: US Navy 1965, NAUI, PADI/BSAC/Jeppesen/Huggins, German, DCIEM, 1 % risk',
    expectation: 'other-model',
    conditions: { waterType: 'salt', descentRateMPerMin: 60 * FEET },
    notes: 'One depth, many tables: shows how widely published limits spread.',
  },
  {
    id: 'padi-rdp',
    title: 'PADI Recreational Dive Planner (Table), imperial',
    publisher: 'PADI / DSAT, as quoted by Divetalking (instructor training site)',
    url: 'https://www.divetalking.com/?p=12542',
    retrieved: RETRIEVED,
    model: 'DSAT, based on Spencer no-stop limits and Doppler trials',
    expectation: 'other-model',
    conditions: { waterType: 'salt', descentRateMPerMin: 60 * FEET },
    notes:
      'Only the two values stated in the article text are used (50 ft and 60 ft). The full table is ' +
      'copyrighted and not reproduced here.',
  },
  {
    id: 'dugong-zhl16c',
    title: 'Dugong Gas Planner (scuba-physics) Bühlmann ZH-L16C no-decompression tests',
    publisher: 'Jiří Pokorný and contributors, MIT licence',
    url: 'https://github.com/jirkapok/GasPlanner/blob/a1db02a17b397d9d79d28b806e8dceab7ebc7e26/projects/scuba-physics/src/lib/algorithm/BuhlmannAlgorithm.nodeco.spec.ts',
    retrieved: RETRIEVED,
    model: 'Bühlmann ZH-L16C with gradient factors (the same model as ours)',
    expectation: 'same-model',
    conditions: { waterType: 'salt', descentRateMPerMin: 20, gfHigh: 1 },
    notes:
      'An independent implementation of our model. Dugong steps the bottom time a whole minute at a ' +
      'time and reports one minute less than the first minute over the limit, so its numbers are ' +
      'always 0–2 minutes shorter than the exact limit. The comparison applies that convention to ' +
      'our exact result and expects identical numbers.',
  },
];

const usnRev7: [number, number | null][] = [
  [10, null],
  [15, null],
  [20, null],
  [25, 1102],
  [30, 371],
  [35, 232],
  [40, 163],
  [45, 125],
  [50, 92],
  [55, 74],
  [60, 63],
  [70, 48],
  [80, 39],
  [90, 33],
  [100, 25],
  [110, 20],
  [120, 15],
  [130, 12],
  [140, 10],
  [150, 8],
  [160, 7],
  [170, 6],
  [180, 6],
  [190, 5],
];

const usn1973: [number, number][] = [
  [35, 310],
  [40, 200],
  [50, 100],
  [60, 60],
  [70, 50],
  [80, 40],
  [90, 30],
  [100, 25],
  [110, 20],
  [120, 15],
  [130, 10],
];

const huggins100fsw: [string, number][] = [
  ['US Navy (1965)', 25],
  ['NAUI', 22],
  ['PADI, BSAC, Jeppesen, Huggins', 20],
  ['German tables', 18],
  ['DCIEM', 17],
  ['Maximum likelihood, 1 % risk', 8],
];

const dugong: Record<string, { water: WaterType; gfHigh: number; rows: [number, number][] }> = {
  'Salt water, GF 100/100': {
    water: 'salt',
    gfHigh: 1,
    rows: [
      [10, 403],
      [12, 173],
      [15, 87],
      [18, 57],
      [21, 40],
      [24, 28],
      [27, 21],
      [30, 16],
      [33, 13],
      [36, 10],
      [39, 9],
      [42, 8],
      [100, 5],
    ],
  },
  'Fresh water, GF 100/100': {
    water: 'fresh',
    gfHigh: 1,
    rows: [
      [10, 473],
      [12, 195],
      [15, 94],
      [18, 61],
      [21, 43],
      [24, 30],
      [27, 23],
      [30, 17],
      [33, 14],
      [36, 11],
      [39, 9],
      [42, 9],
      [100, 5],
    ],
  },
  'Fresh water, GF 40/85': {
    water: 'fresh',
    gfHigh: 0.85,
    rows: [
      [10, 268],
      [12, 134],
      [15, 72],
      [18, 45],
      [21, 30],
      [24, 21],
      [27, 16],
      [30, 13],
      [33, 10],
      [36, 8],
      [39, 7],
      [42, 7],
      [100, 4],
    ],
  },
};

/** Variant settings for same-model sources that test several water types or GFs. */
export const DUGONG_VARIANTS = Object.fromEntries(
  Object.entries(dugong).map(([name, v]) => [name, { waterType: v.water, gfHigh: v.gfHigh }]),
) as Readonly<Record<string, { waterType: WaterType; gfHigh: number }>>;

export const CASES: readonly ReferenceCase[] = [
  ...usnRev7.map(([depth, limitMin]) => ({
    sourceId: 'usn-rev7',
    depth,
    depthUnit: 'ft' as const,
    limitMin,
  })),
  ...usn1973.map(([depth, limitMin]) => ({
    sourceId: 'usn-1973-cfr',
    depth,
    depthUnit: 'ft' as const,
    limitMin,
  })),
  ...huggins100fsw.map(([variant, limitMin]) => ({
    sourceId: 'huggins-1992',
    depth: 100,
    depthUnit: 'ft' as const,
    limitMin,
    variant,
  })),
  { sourceId: 'padi-rdp', depth: 50, depthUnit: 'ft', limitMin: 80 },
  { sourceId: 'padi-rdp', depth: 60, depthUnit: 'ft', limitMin: 55 },
  ...Object.entries(dugong).flatMap(([variant, v]) =>
    v.rows.map(([depth, limitMin]) => ({
      sourceId: 'dugong-zhl16c',
      depth,
      depthUnit: 'm' as const,
      limitMin,
      variant,
    })),
  ),
];

export function sourceById(id: string): ReferenceSource {
  const source = SOURCES.find((s) => s.id === id);
  if (!source) throw new Error(`Unknown reference source: ${id}`);
  return source;
}

export function depthInMetres(c: ReferenceCase): number {
  return c.depthUnit === 'm' ? c.depth : c.depth * FEET;
}
