import type { PlanWarning } from '@dive-planner/engine';
import { formatDepth, formatPressure, formatRate, type UnitPreferences } from '@dive-planner/units';

/**
 * Plain-language text for each engine warning, in the diver's units. All
 * user-facing strings for warnings live here so they can be translated.
 */
export function warningText(warning: PlanWarning, units: UnitPreferences): string {
  const v = (key: string) => warning.values[key] ?? Number.NaN;
  const minutes = (key: string) => `${Math.floor(v(key))} min`;
  const depth = (key: string) => formatDepth(v(key), units);
  const pressure = (key: string, rounding: 'up' | 'down') =>
    formatPressure(v(key), units, rounding);

  switch (warning.code) {
    case 'beyond-no-deco-limit':
      return `Bottom time ${minutes('bottomTimeMin')} is past the no-decompression limit of ${minutes('maxBottomTimeMin')}. This dive needs decompression stops, which this planner does not plan yet.`;
    case 'ceiling-during-ascent':
      return 'The ceiling rises above the surface during the ascent. Shorten the bottom time.';
    case 'ppo2-critical':
      return `ppO₂ on the bottom is ${v('ppO2').toFixed(2)}, above the absolute limit of ${v('limit').toFixed(1)}. Oxygen toxicity risk: choose a leaner mix or a shallower depth.`;
    case 'ppo2-above-limit':
      return `ppO₂ on the bottom is ${v('ppO2').toFixed(2)}, above your limit of ${v('limit').toFixed(2)}. Choose a leaner mix or a shallower depth.`;
    case 'deeper-than-recreational-air-limit':
      return `Deeper than ${depth('limitM')}, the usual limit for recreational air diving.`;
    case 'narcosis':
      return `Equivalent narcotic depth is ${depth('endM')}. Expect noticeable narcosis past ${depth('thresholdM')}.`;
    case 'out-of-gas':
      return `You run out of gas before the end of the dive: ${pressure('shortfallBar', 'up')} short.`;
    case 'reserve-breached':
      return `You start the ascent with ${pressure('pressureAtAscentBar', 'down')}, below the minimum gas of ${pressure('minimumGasBar', 'up')} needed to bring yourself and a buddy up.`;
    case 'breathing-rate-unusual':
      return `A breathing rate of ${formatRate(v('rateLpm'), units)} is outside the usual ${formatRate(v('minLpm'), units)} to ${formatRate(v('maxLpm'), units)}. Check the value.`;
    case 'fast-ascent':
      return `An ascent rate of ${depth('rateMPerMin')}/min is faster than the recommended ${depth('limitMPerMin')}/min.`;
  }
}

export const PHASE_LABELS = {
  descent: 'Descent',
  bottom: 'Bottom',
  ascent: 'Ascent',
  'safety-stop': 'Safety stop',
} as const;
