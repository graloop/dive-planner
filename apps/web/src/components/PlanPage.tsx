import {
  CYLINDER_PRESETS,
  createEnvironment,
  depthToPressure,
  gasName,
  maxBottomTime,
  maximumOperatingDepth,
  nitrox,
  planNoDecoDive,
  type NoDecoPlan,
} from '@dive-planner/engine';
import {
  displayDepth,
  formatDepth,
  formatMinutes,
  formatPressure,
  formatVolume,
  fromBar,
  fromLitres,
  fromMetres,
  LITRES_PER_CUBIC_FOOT,
  toBar,
  toLitres,
  toMetres,
  UNIT_LABELS,
  type UnitPreferences,
} from '@dive-planner/units';
import { useMemo } from 'react';
import { cylinderOf, toPlanInput, type DiveInput } from '../dive.ts';
import { PHASE_LABELS, warningText } from '../messages.ts';
import type { Settings } from '../settings.ts';
import { NumberField } from './NumberField.tsx';
import { ProfileChart } from './ProfileChart.tsx';

interface PlanPageProps {
  readonly dive: DiveInput;
  readonly onDiveChange: (dive: DiveInput) => void;
  readonly settings: Settings;
}

export function PlanPage({ dive, onDiveChange, settings }: PlanPageProps) {
  const { units } = settings;
  const result = useMemo(() => {
    try {
      return { plan: planNoDecoDive(toPlanInput(dive, settings)), error: null };
    } catch (error) {
      return { plan: null, error: error instanceof Error ? error.message : String(error) };
    }
  }, [dive, settings]);

  return (
    <div className="plan-layout">
      <PlanForm dive={dive} onChange={onDiveChange} units={units} settings={settings} />
      <section className="results" aria-live="polite">
        {result.plan ? (
          <PlanResults plan={result.plan} units={units} settings={settings} />
        ) : (
          <p className="callout danger">This plan cannot be computed: {result.error}</p>
        )}
      </section>
    </div>
  );
}

function PlanForm({
  dive,
  onChange,
  units,
  settings,
}: {
  dive: DiveInput;
  onChange: (dive: DiveInput) => void;
  units: UnitPreferences;
  settings: Settings;
}) {
  const set = (patch: Partial<DiveInput>) => onChange({ ...dive, ...patch });
  const depthUnit = UNIT_LABELS[units.depth];
  const pressureUnit = UNIT_LABELS[units.pressure];
  const rateUnit = `${UNIT_LABELS[units.volume]}/min`;
  const cylinder = cylinderOf(dive);
  const imperialVolume = units.volume === 'cuft';
  const mod = maximumOperatingDepth(
    nitrox(dive.o2Percent),
    settings.maxPpO2,
    createEnvironment({ altitudeM: settings.altitudeM, waterType: settings.waterType }),
  );

  return (
    <form className="panel plan-form" onSubmit={(e) => e.preventDefault()} aria-label="Dive plan">
      <h2>Dive</h2>
      <NumberField
        label="Depth"
        unit={depthUnit}
        value={fromMetres(dive.depthM, units.depth)}
        decimals={units.depth === 'm' ? 1 : 0}
        min={1}
        max={units.depth === 'm' ? 60 : 200}
        onChange={(v) => set({ depthM: toMetres(v, units.depth) })}
      />
      <NumberField
        label="Bottom time"
        unit="min"
        value={dive.bottomTimeMin}
        min={1}
        max={600}
        hint="From leaving the surface to leaving the bottom, as tables count it."
        onChange={(v) => set({ bottomTimeMin: v })}
      />

      <h2>Gas</h2>
      <NumberField
        label="Oxygen"
        unit="%"
        value={dive.o2Percent}
        min={21}
        max={40}
        hint={`${gasName(nitrox(dive.o2Percent))} · MOD ${formatDepth(mod, units, 'down')} at ppO₂ ${settings.maxPpO2}`}
        onChange={(v) => set({ o2Percent: v })}
      />
      <div className="field">
        <label htmlFor="cylinder">Cylinder</label>
        <select
          id="cylinder"
          value={dive.cylinderPreset}
          onChange={(e) => set({ cylinderPreset: Number(e.target.value) })}
        >
          {CYLINDER_PRESETS.map((c, i) => (
            <option key={c.name} value={i}>
              {c.name}
            </option>
          ))}
          <option value={-1}>Custom</option>
        </select>
      </div>
      {dive.cylinderPreset === -1 && (
        <div className="field-row">
          <NumberField
            label={imperialVolume ? 'Rated capacity' : 'Water volume'}
            unit={UNIT_LABELS[units.volume]}
            decimals={1}
            min={1}
            max={imperialVolume ? 400 : 50}
            value={
              imperialVolume
                ? (cylinder.waterVolumeL * cylinder.workingPressureBar) / LITRES_PER_CUBIC_FOOT
                : cylinder.waterVolumeL
            }
            onChange={(v) =>
              set({
                customCylinder: {
                  ...dive.customCylinder,
                  waterVolumeL: imperialVolume
                    ? (v * LITRES_PER_CUBIC_FOOT) / dive.customCylinder.workingPressureBar
                    : v,
                },
              })
            }
          />
          <NumberField
            label="Working pressure"
            unit={pressureUnit}
            min={1}
            value={fromBar(cylinder.workingPressureBar, units.pressure)}
            onChange={(v) => {
              const workingPressureBar = toBar(v, units.pressure);
              // Imperial cylinders keep their rated capacity when the working pressure changes.
              const waterVolumeL = imperialVolume
                ? (dive.customCylinder.waterVolumeL * dive.customCylinder.workingPressureBar) /
                  workingPressureBar
                : dive.customCylinder.waterVolumeL;
              set({ customCylinder: { ...dive.customCylinder, workingPressureBar, waterVolumeL } });
            }}
          />
        </div>
      )}
      <NumberField
        label="Start pressure"
        unit={pressureUnit}
        min={1}
        max={units.pressure === 'bar' ? 350 : 5000}
        value={fromBar(dive.startPressureBar, units.pressure)}
        onChange={(v) => set({ startPressureBar: toBar(v, units.pressure) })}
      />

      <h2>Breathing rate (SAC)</h2>
      <p className="hint">
        Gas you breathe per minute at the surface. Use your own numbers from past dives.
      </p>
      <div className="field-row">
        <NumberField
          label="Working"
          unit={rateUnit}
          decimals={imperialVolume ? 2 : 1}
          step={imperialVolume ? 0.01 : 0.5}
          min={imperialVolume ? 0.1 : 3}
          max={imperialVolume ? 3 : 80}
          value={fromLitres(dive.workingSacLpm, units.volume)}
          onChange={(v) => set({ workingSacLpm: toLitres(v, units.volume) })}
        />
        <NumberField
          label="Relaxed"
          unit={rateUnit}
          decimals={imperialVolume ? 2 : 1}
          step={imperialVolume ? 0.01 : 0.5}
          min={imperialVolume ? 0.1 : 3}
          max={imperialVolume ? 3 : 80}
          hint="Used at the safety stop."
          value={fromLitres(dive.relaxedSacLpm, units.volume)}
          onChange={(v) => set({ relaxedSacLpm: toLitres(v, units.volume) })}
        />
      </div>
    </form>
  );
}

function PlanResults({
  plan,
  units,
  settings,
}: {
  plan: NoDecoPlan;
  units: UnitPreferences;
  settings: Settings;
}) {
  const remainingAtLimit = plan.maxBottomTimeMin - plan.input.bottomTimeMin;
  const gasOk =
    plan.gas.pressureAtAscentBar >= plan.gas.minimumGasBar && plan.gas.endPressureBar >= 0;
  const status =
    !plan.withinNoDecoLimit || plan.decompressionRequired ? 'danger' : gasOk ? 'ok' : 'danger';

  return (
    <>
      <div className="summary">
        <Stat
          label="No-deco limit"
          value={formatMinutes(plan.maxBottomTimeMin)}
          detail={
            plan.withinNoDecoLimit
              ? Number.isFinite(remainingAtLimit)
                ? `${Math.floor(remainingAtLimit)} min to spare`
                : 'no limit at this depth'
              : 'exceeded'
          }
          tone={plan.withinNoDecoLimit ? 'ok' : 'danger'}
        />
        <Stat
          label="Runtime"
          value={formatMinutes(plan.runtimeMin, 'up')}
          detail="surface to surface"
        />
        <Stat
          label="Gas at ascent"
          value={formatPressure(Math.max(0, plan.gas.pressureAtAscentBar), units, 'down')}
          detail={
            plan.gas.pressureAtAscentBar < 0
              ? 'out of gas before the ascent'
              : `minimum ${formatPressure(plan.gas.minimumGasBar, units, 'up')}`
          }
          tone={gasOk ? 'ok' : 'danger'}
        />
        <Stat
          label="Gas at surface"
          value={formatPressure(Math.max(0, plan.gas.endPressureBar), units, 'down')}
          detail={`${formatVolume(plan.gas.usedL, units, 'up')} used`}
        />
        <Stat
          label="ppO₂ on bottom"
          value={plan.bottomPpO2.toFixed(2)}
          detail={`limit ${settings.maxPpO2}`}
          tone={plan.bottomPpO2 > settings.maxPpO2 ? 'danger' : 'ok'}
        />
      </div>

      {plan.warnings.length > 0 ? (
        <ul className="warnings">
          {plan.warnings.map((w) => (
            <li key={w.code} className={`callout ${w.severity}`}>
              {warningText(w, units)}
            </li>
          ))}
        </ul>
      ) : (
        status === 'ok' && (
          <p className="callout ok">Within the no-decompression limit, with enough gas.</p>
        )
      )}

      <section className="panel">
        <h2>Profile</h2>
        <ProfileChart plan={plan} units={units} />
        <p className="hint">
          Limiting compartment: {plan.leadingCompartment ?? 'none'} of 16 · GF{' '}
          {Math.round(settings.gfLow * 100)}/{Math.round(settings.gfHigh * 100)} ·{' '}
          {settings.waterType === 'salt'
            ? 'salt'
            : settings.waterType === 'fresh'
              ? 'fresh'
              : 'EN 13319'}{' '}
          water
          {settings.altitudeM > 0 ? ` at ${formatDepth(settings.altitudeM, units)} altitude` : ''}
        </p>
      </section>

      <section className="panel slate">
        <h2>Slate</h2>
        <div className="table-scroll">
          <table className="nowrap">
            <thead>
              <tr>
                <th scope="col">Phase</th>
                <th scope="col">Depth</th>
                <th scope="col">Run time</th>
                <th scope="col">Duration</th>
                <th scope="col">Gas used</th>
              </tr>
            </thead>
            <tbody>
              {plan.segments.map((s) => (
                <tr key={`${s.phase}-${s.startTimeMin}`}>
                  <td>{PHASE_LABELS[s.phase]}</td>
                  <td>
                    {s.startDepthM === s.endDepthM
                      ? formatDepth(s.endDepthM, units)
                      : `${displayDepth(s.startDepthM, units)} → ${formatDepth(s.endDepthM, units)}`}
                  </td>
                  <td>{formatClock(s.startTimeMin + s.durationMin)}</td>
                  <td>{formatClock(s.durationMin)}</td>
                  <td>{formatVolume(s.gasUsedL, units, 'up')}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <p className="hint print-only">
          {gasName(plan.input.gas)} · SAC {formatVolume(plan.input.breathing.workingLpm, units)}/min
          working, {formatVolume(plan.input.breathing.relaxedLpm, units)}/min relaxed · GF{' '}
          {Math.round(settings.gfLow * 100)}/{Math.round(settings.gfHigh * 100)} · Bühlmann ZH-L16C
          · Dive Planner 0.1.0
        </p>
        <button type="button" className="secondary no-print" onClick={() => window.print()}>
          Print slate
        </button>
      </section>

      <NoDecoTable plan={plan} units={units} />
    </>
  );
}

/** The no-decompression limits for this gas and these settings, like a printed table. */
function NoDecoTable({ plan, units }: { plan: NoDecoPlan; units: UnitPreferences }) {
  const { input } = plan;
  const metric = units.depth === 'm';
  const depths = metric
    ? [9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42]
    : [30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140];
  const rows = depths.map((d) => {
    const depthM = toMetres(d, units.depth);
    const tooDeep =
      input.gas.fO2 * depthToPressure(depthM, input.environment) > input.maxPpO2 + 1e-9;
    return {
      d,
      tooDeep,
      limit: tooDeep
        ? null
        : maxBottomTime({
            depthM,
            gas: input.gas,
            environment: input.environment,
            descentRateMPerMin: input.descentRateMPerMin,
            gfHigh: input.gradientFactors.high,
          }).minutes,
    };
  });

  return (
    <section className="panel">
      <h2>No-deco limits on {gasName(input.gas)}</h2>
      <p className="hint">With your current settings, descent included.</p>
      <div className="ndl-grid">
        {rows.map((r) => (
          <div
            key={r.d}
            className={r.d === Math.round(fromMetres(input.depthM, units.depth)) ? 'current' : ''}
          >
            <span>
              {r.d} {UNIT_LABELS[units.depth]}
            </span>
            <strong>{r.limit === null ? 'past MOD' : formatMinutes(r.limit)}</strong>
          </div>
        ))}
      </div>
    </section>
  );
}

function Stat({
  label,
  value,
  detail,
  tone,
}: {
  label: string;
  value: string;
  detail?: string;
  tone?: 'ok' | 'danger';
}) {
  return (
    <div className={`stat ${tone ?? ''}`}>
      <span className="stat-label">{label}</span>
      <strong className="stat-value">{value}</strong>
      {detail && <span className="stat-detail">{detail}</span>}
    </div>
  );
}

function formatClock(minutes: number): string {
  const total = Math.round(minutes * 60);
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}
