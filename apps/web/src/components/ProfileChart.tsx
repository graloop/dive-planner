import type { NoDecoPlan } from '@dive-planner/engine';
import {
  displayDepth,
  fromMetres,
  displayPressure,
  UNIT_LABELS,
  type UnitPreferences,
} from '@dive-planner/units';
import { scaleLinear } from 'd3-scale';
import { area, line } from 'd3-shape';
import { useState } from 'react';

const WIDTH = 720;
const HEIGHT = 300;
const MARGIN = { top: 28, right: 16, bottom: 36, left: 48 };

interface ProfileChartProps {
  readonly plan: NoDecoPlan;
  readonly units: UnitPreferences;
}

/**
 * Depth over time, with the ceiling (at GF high) shaded from the top. Hover or
 * tap to read depth, ceiling, ppO₂ and cylinder pressure at any moment.
 */
export function ProfileChart({ plan, units }: ProfileChartProps) {
  const [hover, setHover] = useState<number | null>(null);
  const samples = plan.samples;
  const depthUnit = UNIT_LABELS[units.depth];
  const maxDepth = fromMetres(plan.input.depthM, units.depth) * 1.12;

  const x = scaleLinear()
    .domain([0, plan.runtimeMin])
    .range([MARGIN.left, WIDTH - MARGIN.right]);
  const y = scaleLinear()
    .domain([0, maxDepth])
    .range([MARGIN.top, HEIGHT - MARGIN.bottom])
    .nice();

  const depthOf = (m: number) => displayDepth(m, units, 'nearest');
  const exactDepth = (m: number) => fromMetres(m, units.depth);
  const profile =
    line<(typeof samples)[number]>()
      .x((s) => x(s.timeMin))
      .y((s) => y(exactDepth(s.depthM)))(samples) ?? '';
  const ceilingArea =
    area<(typeof samples)[number]>()
      .x((s) => x(s.timeMin))
      .y0(y(0))
      .y1((s) => y(Math.max(0, exactDepth(s.ceilingDepthM))))(samples) ?? '';
  const hasCeiling = samples.some((s) => s.ceilingDepthM > 0);
  const point = hover === null ? null : samples[hover];

  const onPointer = (event: React.PointerEvent<SVGRectElement>) => {
    const svg = event.currentTarget.ownerSVGElement;
    if (!svg) return;
    const box = svg.getBoundingClientRect();
    const time = x.invert(((event.clientX - box.left) / box.width) * WIDTH);
    let nearest = 0;
    samples.forEach((s, i) => {
      if (Math.abs(s.timeMin - time) < Math.abs((samples[nearest]?.timeMin ?? 0) - time))
        nearest = i;
    });
    setHover(nearest);
  };

  return (
    <figure className="chart">
      <svg
        viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
        role="img"
        aria-label={`Dive profile: ${depthOf(plan.input.depthM)} ${depthUnit} for ${Math.round(plan.runtimeMin)} minutes`}
      >
        <g className="grid">
          {y.ticks(5).map((t) => (
            <g key={`y${t}`}>
              <line x1={MARGIN.left} x2={WIDTH - MARGIN.right} y1={y(t)} y2={y(t)} />
              <text x={MARGIN.left - 8} y={y(t) + 4} textAnchor="end">
                {t}
              </text>
            </g>
          ))}
          {x.ticks(8).map((t) => (
            <text key={`x${t}`} x={x(t)} y={HEIGHT - MARGIN.bottom + 18} textAnchor="middle">
              {t}
            </text>
          ))}
          <text x={WIDTH - MARGIN.right} y={HEIGHT - 4} textAnchor="end">
            minutes
          </text>
          <text x={MARGIN.left - 8} y={MARGIN.top - 14} textAnchor="end">
            {depthUnit}
          </text>
        </g>
        {hasCeiling && <path className="ceiling" d={ceilingArea} />}
        <path className="profile" d={profile} />
        {point && (
          <g className="cursor">
            <line
              x1={x(point.timeMin)}
              x2={x(point.timeMin)}
              y1={MARGIN.top}
              y2={HEIGHT - MARGIN.bottom}
            />
            <circle cx={x(point.timeMin)} cy={y(exactDepth(point.depthM))} r={4} />
          </g>
        )}
        <rect
          className="hit"
          x={MARGIN.left}
          y={MARGIN.top}
          width={WIDTH - MARGIN.left - MARGIN.right}
          height={HEIGHT - MARGIN.top - MARGIN.bottom}
          onPointerMove={onPointer}
          onPointerDown={onPointer}
          onPointerLeave={() => setHover(null)}
        />
      </svg>
      <figcaption>
        {point ? (
          <>
            <strong>{point.timeMin.toFixed(1)} min</strong> · depth {depthOf(point.depthM)}{' '}
            {depthUnit} · ceiling{' '}
            {point.ceilingDepthM > 0 ? `${depthOf(point.ceilingDepthM)} ${depthUnit}` : 'none'} ·
            ppO₂ {point.ppO2.toFixed(2)} · cylinder{' '}
            {displayPressure(point.cylinderPressureBar, units, 'down')}{' '}
            {UNIT_LABELS[units.pressure]}
          </>
        ) : (
          <>Hover or tap the profile to read depth, ceiling, ppO₂ and gas at any moment.</>
        )}
      </figcaption>
    </figure>
  );
}
