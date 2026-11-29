/**
 * Validation against published dive tables and an independent implementation
 * of the same model. See docs/validation.md for the full comparison report
 * (regenerate with `npm run validation-report`).
 */
import { describe, expect, it } from 'vitest';
import { compareAll, formatLimit, type Comparison } from './compare.ts';
import { CASES, SOURCES } from './references.ts';

const comparisons = compareAll();
const bySource = (id: string) => comparisons.filter((c) => c.source.id === id);
const label = (c: Comparison) =>
  `${c.reference.depth} ${c.reference.depthUnit}${c.reference.variant ? ` (${c.reference.variant})` : ''}`;
const feet = (c: Comparison) => c.reference.depth;

describe('reference data', () => {
  it('cites a source for every case', () => {
    for (const c of CASES) expect(SOURCES.map((s) => s.id)).toContain(c.sourceId);
  });

  it('has a retrieval date and a link for every source', () => {
    for (const s of SOURCES) {
      expect(s.url).toMatch(/^https:\/\//);
      expect(s.retrieved).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    }
  });
});

describe('Dugong (Bühlmann ZH-L16C, independent implementation)', () => {
  it.each(bySource('dugong-zhl16c').map((c) => [label(c), c] as const))(
    '%s matches exactly',
    (_label, c) => {
      expect(c.oursAsSourceRounds).toBe(c.published);
    },
  );
});

describe('U.S. Navy Diving Manual, Revision 7', () => {
  const rows = bySource('usn-rev7');

  it('agrees that 10 to 20 fsw has no limit', () => {
    for (const c of rows.filter((r) => feet(r) <= 20)) {
      expect(c.published).toBe(Number.POSITIVE_INFINITY);
      expect(c.ours[1]).toBe(Number.POSITIVE_INFINITY);
    }
  });

  it('is more conservative than the Navy from 45 to 140 fsw, even at GF 100', () => {
    for (const c of rows.filter((r) => feet(r) >= 45 && feet(r) <= 140)) {
      expect(c.ours[1], label(c)).toBeLessThan(c.published);
    }
  });

  it('is within 3 minutes of the Navy from 150 to 190 fsw at GF 100', () => {
    for (const c of rows.filter((r) => feet(r) >= 150)) {
      expect(Math.abs(c.ours[1] - c.published), label(c)).toBeLessThan(3);
    }
  });
});

describe('U.S. Navy 1973 limits (46 CFR 197)', () => {
  it('is more conservative at every listed depth from 40 to 130 fsw, even at GF 100', () => {
    for (const c of bySource('usn-1973-cfr').filter((r) => feet(r) >= 40)) {
      expect(c.ours[1], label(c)).toBeLessThan(c.published);
    }
  });
});

describe('Huggins (1992): six tables at 100 fsw', () => {
  it('falls inside the spread of published tables at GF 100', () => {
    const rows = bySource('huggins-1992');
    const published = rows.map((c) => c.published);
    const ours = rows[0]!.ours[1];
    expect(ours).toBeGreaterThanOrEqual(Math.min(...published));
    expect(ours).toBeLessThanOrEqual(Math.max(...published));
  });
});

describe('PADI Recreational Dive Planner', () => {
  it('is more conservative than the RDP at the default GF 85', () => {
    for (const c of bySource('padi-rdp')) {
      expect(c.ours[0.85], label(c)).toBeLessThan(c.published);
    }
  });
});

describe('golden values', () => {
  it('have not changed (review any diff before accepting it)', () => {
    const golden = comparisons.map((c) => ({
      case: `${c.source.id} ${label(c)}`,
      published: formatLimit(c.published),
      ours: Object.fromEntries(
        Object.entries(c.ours).map(([gf, m]) => [`gf${gf}`, formatLimit(m, 1)]),
      ),
    }));
    expect(golden).toMatchSnapshot();
  });
});
