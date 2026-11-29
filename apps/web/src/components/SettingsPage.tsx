import type { WaterType } from '@dive-planner/engine';
import {
  fromMetres,
  toMetres,
  UNIT_LABELS,
  unitSystemOf,
  type DepthUnit,
  type PressureUnit,
  type TemperatureUnit,
  type UnitPreferences,
  type VolumeUnit,
} from '@dive-planner/units';
import { DEFAULT_SETTINGS, withUnitSystem, type Settings } from '../settings.ts';
import { NumberField } from './NumberField.tsx';

interface SettingsPageProps {
  readonly settings: Settings;
  readonly onChange: (settings: Settings) => void;
}

export function SettingsPage({ settings, onChange }: SettingsPageProps) {
  const set = (patch: Partial<Settings>) => onChange({ ...settings, ...patch });
  const setUnit = (patch: Partial<UnitPreferences>) =>
    set({ units: { ...settings.units, ...patch } });
  const { units } = settings;
  const system = unitSystemOf(units);
  const depthUnit = UNIT_LABELS[units.depth];
  const depth = (m: number) => fromMetres(m, units.depth);
  const metres = (v: number) => toMetres(v, units.depth);

  return (
    <div className="settings">
      <section className="panel">
        <h2>Units</h2>
        <div className="segmented" role="radiogroup" aria-label="Unit system">
          {(['metric', 'imperial'] as const).map((s) => (
            <button
              key={s}
              type="button"
              role="radio"
              aria-checked={system === s}
              className={system === s ? 'active' : ''}
              onClick={() => onChange(withUnitSystem(settings, s))}
            >
              {s === 'metric' ? 'Metric' : 'Imperial'}
            </button>
          ))}
        </div>
        <p className="hint">
          {system === 'custom' ? 'Mixed units. ' : ''}Pick a system, then change any single unit
          below.
        </p>
        <div className="field-grid">
          <UnitSelect<DepthUnit>
            label="Depth"
            value={units.depth}
            options={['m', 'ft']}
            onChange={(depth) => setUnit({ depth })}
          />
          <UnitSelect<PressureUnit>
            label="Pressure"
            value={units.pressure}
            options={['bar', 'psi']}
            onChange={(pressure) => setUnit({ pressure })}
          />
          <UnitSelect<VolumeUnit>
            label="Volume"
            value={units.volume}
            options={['L', 'cuft']}
            onChange={(volume) => setUnit({ volume })}
          />
          <UnitSelect<TemperatureUnit>
            label="Temperature"
            value={units.temperature}
            options={['C', 'F']}
            onChange={(temperature) => setUnit({ temperature })}
          />
        </div>
      </section>

      <section className="panel">
        <h2>Water and altitude</h2>
        <div className="field-grid">
          <div className="field">
            <label htmlFor="water">Water</label>
            <select
              id="water"
              value={settings.waterType}
              onChange={(e) => set({ waterType: e.target.value as WaterType })}
            >
              <option value="salt">Salt (1030 kg/m³)</option>
              <option value="en13319">EN 13319 (1020 kg/m³)</option>
              <option value="fresh">Fresh (1000 kg/m³)</option>
            </select>
          </div>
          <NumberField
            label="Altitude"
            unit={depthUnit}
            min={0}
            max={units.depth === 'm' ? 4000 : 13000}
            value={depth(settings.altitudeM)}
            onChange={(v) => set({ altitudeM: metres(v) })}
          />
        </div>
      </section>

      <section className="panel">
        <h2>Conservatism</h2>
        <div className="field-grid">
          <NumberField
            label="GF low"
            unit="%"
            min={10}
            max={100}
            value={Math.round(settings.gfLow * 100)}
            hint="Sets the first stop on deco dives (coming in phase 2)."
            onChange={(v) => set({ gfLow: v / 100, gfHigh: Math.max(settings.gfHigh, v / 100) })}
          />
          <NumberField
            label="GF high"
            unit="%"
            min={10}
            max={100}
            value={Math.round(settings.gfHigh * 100)}
            hint="Sets the no-deco limit. Lower is more conservative."
            onChange={(v) => set({ gfHigh: v / 100, gfLow: Math.min(settings.gfLow, v / 100) })}
          />
          <NumberField
            label="Max ppO₂ (bottom)"
            min={1}
            max={1.6}
            step={0.05}
            decimals={2}
            value={settings.maxPpO2}
            onChange={(v) => set({ maxPpO2: v })}
          />
        </div>
      </section>

      <section className="panel">
        <h2>Ascent and descent</h2>
        <div className="field-grid">
          <NumberField
            label="Descent rate"
            unit={`${depthUnit}/min`}
            min={1}
            value={depth(settings.descentRateMPerMin)}
            onChange={(v) => set({ descentRateMPerMin: metres(v) })}
          />
          <NumberField
            label="Ascent rate"
            unit={`${depthUnit}/min`}
            min={1}
            value={depth(settings.ascentRateMPerMin)}
            onChange={(v) => set({ ascentRateMPerMin: metres(v) })}
          />
        </div>
        <label className="checkbox">
          <input
            type="checkbox"
            checked={settings.safetyStop}
            onChange={(e) => set({ safetyStop: e.target.checked })}
          />
          Safety stop
        </label>
        {settings.safetyStop && (
          <div className="field-grid">
            <NumberField
              label="Safety stop depth"
              unit={depthUnit}
              min={1}
              value={depth(settings.safetyStopDepthM)}
              onChange={(v) => set({ safetyStopDepthM: metres(v) })}
            />
            <NumberField
              label="Safety stop time"
              unit="min"
              min={0}
              max={30}
              value={settings.safetyStopMin}
              onChange={(v) => set({ safetyStopMin: v })}
            />
          </div>
        )}
      </section>

      <section className="panel">
        <h2>Gas reserve</h2>
        <p className="hint">
          Minimum gas: enough for you and an out-of-gas buddy, breathing hard, to sort out the
          problem and make the full ascent.
        </p>
        <div className="field-grid">
          <NumberField
            label="Stress factor"
            unit="×"
            min={1}
            max={4}
            step={0.1}
            decimals={1}
            value={settings.stressFactor}
            onChange={(v) => set({ stressFactor: v })}
          />
          <NumberField
            label="Divers sharing"
            min={1}
            max={4}
            value={settings.teamSize}
            onChange={(v) => set({ teamSize: Math.round(v) })}
          />
          <NumberField
            label="Problem-solving time"
            unit="min"
            min={0}
            max={10}
            step={0.5}
            decimals={1}
            value={settings.problemSolvingMin}
            onChange={(v) => set({ problemSolvingMin: v })}
          />
        </div>
      </section>

      <button type="button" className="secondary" onClick={() => onChange(DEFAULT_SETTINGS)}>
        Reset to defaults
      </button>
    </div>
  );
}

function UnitSelect<T extends keyof typeof UNIT_LABELS>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: readonly T[];
  onChange: (value: T) => void;
}) {
  const id = `unit-${label.toLowerCase()}`;
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <select id={id} value={value} onChange={(e) => onChange(e.target.value as T)}>
        {options.map((o) => (
          <option key={o} value={o}>
            {UNIT_LABELS[o]}
          </option>
        ))}
      </select>
    </div>
  );
}
