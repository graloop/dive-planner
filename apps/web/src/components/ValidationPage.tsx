import { AIR, createEnvironment, maxBottomTime } from '@dive-planner/engine';
import {
  compareAll,
  formatLimit,
  GF_HIGHS,
  SOURCES,
  type Comparison,
  type ReferenceSource,
} from '@dive-planner/engine/validation';
import { fromMetres, UNIT_LABELS, type UnitPreferences } from '@dive-planner/units';
import { scaleLinear, scaleLog } from 'd3-scale';
import { line } from 'd3-shape';
import { useMemo } from 'react';

const WIDTH = 720;
const HEIGHT = 380;
const MARGIN = { top: 28, right: 24, bottom: 40, left: 52 };
const CHART_SOURCES = ['usn-rev7', 'usn-1973-cfr', 'padi-rdp', 'huggins-1992'] as const;

export function ValidationPage({ units }: { units: UnitPreferences }) {
  const comparisons = useMemo(() => compareAll(), []);
  const bySource = (id: string) => comparisons.filter((c) => c.source.id === id);
  const sameModel = comparisons.filter((c) => c.source.expectation === 'same-model');
  const exact = sameModel.filter((c) => c.oursAsSourceRounds === c.published).length;

  return (
    <div className="validation">
      <section className="panel">
        <h2>How this planner is checked</h2>
        <p>
          Every no-decompression limit below was copied from a published source and is compared with
          this planner's engine on every code change. An independent program running the same
          Bühlmann model must match exactly. Tables built on other models must stay in their
          documented relation to ours.
        </p>
        <p className={`callout ${exact === sameModel.length ? 'ok' : 'danger'}`}>
          Same model (Dugong, Bühlmann ZH-L16C): {exact} of {sameModel.length} limits match exactly.
        </p>
      </section>

      <section className="panel">
        <h2>Our limits against published tables</h2>
        <NdlChart comparisons={comparisons} units={units} />
        <p className="hint">
          Air, salt water, descent 60 ft/min. Lines are this planner at three GF high settings; dots
          are published limits. Log scale.
        </p>
      </section>

      {SOURCES.map((source) => (
        <SourceTable key={source.id} source={source} rows={bySource(source.id)} units={units} />
      ))}
    </div>
  );
}

function NdlChart({ comparisons, units }: { comparisons: Comparison[]; units: UnitPreferences }) {
  const curves = useMemo(() => {
    const env = createEnvironment({ waterType: 'salt' });
    const depths = Array.from({ length: 49 }, (_, i) => 9 + i);
    return GF_HIGHS.map((gfHigh) => ({
      gfHigh,
      points: depths
        .map((depthM) => ({
          depthM,
          minutes: maxBottomTime({
            depthM,
            gas: AIR,
            environment: env,
            descentRateMPerMin: 18.288,
            gfHigh,
          }).minutes,
        }))
        .filter((p) => Number.isFinite(p.minutes) && p.minutes <= 1000),
    }));
  }, []);

  const depthOf = (m: number) => fromMetres(m, units.depth);
  const x = scaleLinear()
    .domain([depthOf(9), depthOf(58)])
    .range([MARGIN.left, WIDTH - MARGIN.right]);
  const y = scaleLog()
    .domain([4, 1000])
    .range([HEIGHT - MARGIN.bottom, MARGIN.top]);
  const path = line<{ depthM: number; minutes: number }>()
    .x((p) => x(depthOf(p.depthM)))
    .y((p) => y(p.minutes));
  const dots = comparisons.filter(
    (c) =>
      (CHART_SOURCES as readonly string[]).includes(c.source.id) &&
      Number.isFinite(c.published) &&
      c.published <= 1000 &&
      c.depthM >= 9,
  );
  const yTicks = [5, 10, 20, 50, 100, 200, 500, 1000];

  return (
    <figure className="chart">
      <svg
        viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
        role="img"
        aria-label="No-decompression limit by depth: this planner against published tables"
      >
        <g className="grid">
          {yTicks.map((t) => (
            <g key={t}>
              <line x1={MARGIN.left} x2={WIDTH - MARGIN.right} y1={y(t)} y2={y(t)} />
              <text x={MARGIN.left - 8} y={y(t) + 4} textAnchor="end">
                {t}
              </text>
            </g>
          ))}
          {x.ticks(8).map((t) => (
            <text key={t} x={x(t)} y={HEIGHT - MARGIN.bottom + 18} textAnchor="middle">
              {t}
            </text>
          ))}
          <text x={WIDTH - MARGIN.right} y={HEIGHT - 6} textAnchor="end">
            depth ({UNIT_LABELS[units.depth]})
          </text>
          <text x={MARGIN.left - 8} y={MARGIN.top - 8} textAnchor="end">
            min
          </text>
        </g>
        {curves.map((c, i) => (
          <path key={c.gfHigh} className={`series s${i + 1}`} d={path(c.points) ?? ''} />
        ))}
        {dots.map((c) => (
          <g key={`${c.source.id}-${c.reference.depth}-${c.reference.variant ?? ''}`}>
            <circle
              className={`dot src-${c.source.id}`}
              cx={x(depthOf(c.depthM))}
              cy={y(c.published)}
              r={c.source.id === 'huggins-1992' ? 3.5 : 4.5}
            >
              <title>
                {c.source.title}
                {c.reference.variant ? ` (${c.reference.variant})` : ''}: {c.reference.depth}{' '}
                {c.reference.depthUnit} → {c.published} min
              </title>
            </circle>
          </g>
        ))}
      </svg>
      <figcaption className="legend">
        {GF_HIGHS.map((gf, i) => (
          <span key={gf}>
            <i className={`swatch line s${i + 1}`} /> This planner, GF high {gf * 100}
          </span>
        ))}
        <span>
          <i className="swatch dot src-usn-rev7" /> US Navy Rev 7
        </span>
        <span>
          <i className="swatch dot src-usn-1973-cfr" /> US Navy 1973 (46 CFR 197)
        </span>
        <span>
          <i className="swatch dot src-padi-rdp" /> PADI RDP
        </span>
        <span>
          <i className="swatch dot src-huggins-1992" /> Six tables at 100 fsw (Huggins)
        </span>
      </figcaption>
    </figure>
  );
}

function SourceTable({
  source,
  rows,
  units,
}: {
  source: ReferenceSource;
  rows: Comparison[];
  units: UnitPreferences;
}) {
  const depthLabel = (c: Comparison) => {
    const shown =
      c.reference.depthUnit === 'ft' ? `${c.reference.depth} fsw` : `${c.reference.depth} m`;
    const converted =
      units.depth === 'm'
        ? `${c.depthM.toFixed(1)} m`
        : `${Math.round(fromMetres(c.depthM, 'ft'))} ft`;
    return shown.startsWith(converted) ? shown : `${shown} (${converted})`;
  };
  const sameModel = source.expectation === 'same-model';
  const hasVariant = rows.some((r) => r.reference.variant);

  return (
    <section className="panel source">
      <h2>{source.title}</h2>
      <p className="hint">
        {source.publisher} · {source.model} ·{' '}
        <a href={source.url} target="_blank" rel="noreferrer">
          source
        </a>{' '}
        (retrieved {source.retrieved})
      </p>
      <p>{source.notes}</p>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              {hasVariant && <th scope="col">{sameModel ? 'Variant' : 'Table'}</th>}
              <th scope="col">Depth</th>
              <th scope="col">Published</th>
              {sameModel ? (
                <>
                  <th scope="col">Ours, exact</th>
                  <th scope="col">Ours, Dugong rounding</th>
                  <th scope="col">Match</th>
                </>
              ) : (
                <>
                  {GF_HIGHS.map((gf) => (
                    <th key={gf} scope="col">
                      Ours GF {gf * 100}
                    </th>
                  ))}
                  <th scope="col">Δ at GF 100</th>
                </>
              )}
            </tr>
          </thead>
          <tbody>
            {rows.map((c) => {
              const gf = c.reference.variant?.includes('40/85') ? 0.85 : 1;
              const diff = c.ours[1] - c.published;
              return (
                <tr key={`${c.reference.depth}-${c.reference.variant ?? ''}`}>
                  {hasVariant && <td>{c.reference.variant}</td>}
                  <td>{depthLabel(c)}</td>
                  <td>{formatLimit(c.published)}</td>
                  {sameModel ? (
                    <>
                      <td>{formatLimit(c.ours[gf], 2)}</td>
                      <td>{formatLimit(c.oursAsSourceRounds ?? Number.NaN)}</td>
                      <td className={c.oursAsSourceRounds === c.published ? 'good' : 'bad'}>
                        {c.oursAsSourceRounds === c.published ? 'yes' : 'NO'}
                      </td>
                    </>
                  ) : (
                    <>
                      {GF_HIGHS.map((g) => (
                        <td key={g}>{formatLimit(c.ours[g], 1)}</td>
                      ))}
                      <td className={Number.isFinite(diff) ? (diff <= 0 ? 'good' : 'note') : ''}>
                        {Number.isFinite(diff) ? `${diff > 0 ? '+' : ''}${diff.toFixed(1)}` : '—'}
                      </td>
                    </>
                  )}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}
