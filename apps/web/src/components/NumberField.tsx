import { useId, useState } from 'react';

interface NumberFieldProps {
  readonly label: string;
  /** Value in the units shown to the diver (already converted). */
  readonly value: number;
  readonly onChange: (value: number) => void;
  readonly unit?: string;
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  /** Decimals shown when the value comes from outside (e.g. after a unit switch). */
  readonly decimals?: number;
  readonly hint?: string;
}

/**
 * A number input that lets the diver type freely (empty, "1.", "-") and only
 * reports a value once it is a valid number within range.
 */
export function NumberField({
  label,
  value,
  onChange,
  unit,
  min,
  max,
  step = 1,
  decimals = 0,
  hint,
}: NumberFieldProps) {
  const id = useId();
  const shown = formatValue(value, decimals);
  const [text, setText] = useState(shown);
  const [lastValue, setLastValue] = useState(value);

  // When the value changes from outside (units switched, preset picked), show it.
  if (value !== lastValue) {
    setLastValue(value);
    if (Number(text) !== value) setText(shown);
  }

  const parsed = Number(text);
  const invalid =
    text.trim() === '' ||
    !Number.isFinite(parsed) ||
    (min !== undefined && parsed < min) ||
    (max !== undefined && parsed > max);

  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <div className="field-input">
        <input
          id={id}
          type="number"
          inputMode="decimal"
          value={text}
          min={min}
          max={max}
          step={step}
          aria-invalid={invalid}
          aria-describedby={hint ? `${id}-hint` : undefined}
          onChange={(event) => {
            const next = event.target.value;
            setText(next);
            const number = Number(next);
            const inRange =
              next.trim() !== '' &&
              Number.isFinite(number) &&
              (min === undefined || number >= min) &&
              (max === undefined || number <= max);
            if (inRange) {
              setLastValue(number);
              onChange(number);
            }
          }}
          onBlur={() => {
            if (invalid) setText(shown);
          }}
        />
        {unit && <span className="unit">{unit}</span>}
      </div>
      {hint && (
        <p id={`${id}-hint`} className="hint">
          {hint}
        </p>
      )}
    </div>
  );
}

function formatValue(value: number, decimals: number): string {
  return String(Number(value.toFixed(decimals)));
}
