import { gasVolumeL, pressureForVolumeBar, type Cylinder } from './cylinders.ts';
import { depthToPressure, pressureToDepth, type Environment } from './environment.ts';
import { equivalentNarcoticDepth, ppO2, validateGas, type GasMix } from './gas.ts';
import { maxBottomTime } from './ndl.ts';
import { ceiling, loadTissues, saturatedTissues, surfacingGradientFactor } from './tissues.ts';

/** Breathing rates as free gas at surface pressure (SAC / RMV), litres per minute. */
export interface BreathingRates {
  /** Swimming: descent, bottom and ascent. */
  readonly workingLpm: number;
  /** At rest: the safety stop. */
  readonly relaxedLpm: number;
}

/**
 * Minimum gas ("rock bottom"): the gas that must still be in the cylinder when
 * the ascent starts, so the diver can solve a problem and bring an out-of-gas
 * buddy to the surface while both breathe from it.
 */
export interface ReserveSettings {
  /** Multiplier on the working rate for a stressed diver, e.g. 1.5. */
  readonly stressFactor: number;
  /** Divers breathing from this cylinder in an emergency (2 = sharing with a buddy). */
  readonly teamSize: number;
  /** Time at depth to sort out the problem before ascending. */
  readonly problemSolvingMin: number;
}

export interface SafetyStop {
  readonly depthM: number;
  readonly durationMin: number;
}

export interface GradientFactors {
  /** 0–1. Sets the first stop on decompression dives (phase 2). */
  readonly low: number;
  /** 0–1. Sets the no-decompression limit and the surfacing limit. */
  readonly high: number;
}

export interface NoDecoPlanInput {
  readonly depthM: number;
  /** From leaving the surface to leaving the bottom (descent included), as tables count it. */
  readonly bottomTimeMin: number;
  readonly gas: GasMix;
  readonly cylinder: Cylinder;
  readonly startPressureBar: number;
  readonly breathing: BreathingRates;
  readonly environment: Environment;
  readonly gradientFactors: GradientFactors;
  readonly descentRateMPerMin: number;
  readonly ascentRateMPerMin: number;
  readonly safetyStop: SafetyStop | null;
  readonly reserve: ReserveSettings;
  /** Highest ppO₂ allowed on the bottom, e.g. 1.4. */
  readonly maxPpO2: number;
}

export type Phase = 'descent' | 'bottom' | 'ascent' | 'safety-stop';

export interface PlanSegment {
  readonly phase: Phase;
  readonly startTimeMin: number;
  readonly durationMin: number;
  readonly startDepthM: number;
  readonly endDepthM: number;
  /** Free gas breathed during the segment, litres at surface pressure. */
  readonly gasUsedL: number;
}

export interface ProfileSample {
  readonly timeMin: number;
  readonly depthM: number;
  /** Ceiling at GF high, metres; 0 or less means the diver could surface. */
  readonly ceilingDepthM: number;
  readonly ppO2: number;
  readonly cylinderPressureBar: number;
}

export type WarningCode =
  | 'beyond-no-deco-limit'
  | 'ceiling-during-ascent'
  | 'ppo2-above-limit'
  | 'ppo2-critical'
  | 'deeper-than-recreational-air-limit'
  | 'narcosis'
  | 'reserve-breached'
  | 'out-of-gas'
  | 'breathing-rate-unusual'
  | 'fast-ascent';

export type Severity = 'danger' | 'warning' | 'info';

export interface PlanWarning {
  readonly code: WarningCode;
  readonly severity: Severity;
  /** Numbers the message needs, in SI units (metres, bar, minutes, L/min). */
  readonly values: Readonly<Record<string, number>>;
}

export interface NoDecoPlan {
  readonly input: NoDecoPlanInput;
  readonly segments: readonly PlanSegment[];
  readonly samples: readonly ProfileSample[];
  readonly runtimeMin: number;
  /** Longest bottom time (descent included) that stays within the no-decompression limit. */
  readonly maxBottomTimeMin: number;
  /** Compartment number (1–16) that limits the bottom time; null when unlimited. */
  readonly leadingCompartment: number | null;
  readonly withinNoDecoLimit: boolean;
  /** True when the ceiling rises above the surface at any point of the profile. */
  readonly decompressionRequired: boolean;
  /** Highest surfacing gradient factor reached during the dive, 0–1+. */
  readonly maxSurfacingGf: number;
  readonly bottomPpO2: number;
  readonly gas: {
    readonly usedL: number;
    readonly pressureAtAscentBar: number;
    readonly endPressureBar: number;
    readonly minimumGasL: number;
    readonly minimumGasBar: number;
  };
  readonly warnings: readonly PlanWarning[];
}

export const RECREATIONAL_AIR_DEPTH_LIMIT_M = 40;
export const NARCOSIS_END_M = 30;
export const PPO2_CRITICAL = 1.6;
export const BREATHING_RATE_RANGE_LPM = { min: 8, max: 40 } as const;
export const MAX_RECOMMENDED_ASCENT_M_PER_MIN = 10;

const SAMPLE_INTERVAL_MIN = 1 / 6; // 10 s

export function planNoDecoDive(input: NoDecoPlanInput): NoDecoPlan {
  assertValidInput(input);
  const { environment: env, depthM, gas, cylinder, breathing, gradientFactors } = input;
  const surface = env.surfacePressureBar;

  const segments = buildSegments(input);
  const limit = maxBottomTime({
    depthM,
    gas,
    environment: env,
    descentRateMPerMin: input.descentRateMPerMin,
    gfHigh: gradientFactors.high,
  });

  // Walk the profile in 10 s steps for the chart and the ceiling check.
  const samples: ProfileSample[] = [];
  let tissues = saturatedTissues(surface);
  let gasUsedL = 0;
  let maxCeilingBar = Number.NEGATIVE_INFINITY;
  let maxSurfacingGf = 0;
  let pressureAtAscentBar: number | null = null;

  const record = (timeMin: number, depth: number) => {
    const c = ceiling(tissues, gradientFactors.high);
    maxCeilingBar = Math.max(maxCeilingBar, c.pressureBar);
    maxSurfacingGf = Math.max(maxSurfacingGf, surfacingGradientFactor(tissues, surface));
    samples.push({
      timeMin,
      depthM: depth,
      ceilingDepthM: pressureToDepth(c.pressureBar, env),
      ppO2: ppO2(gas, depthToPressure(depth, env)),
      cylinderPressureBar: input.startPressureBar - pressureForVolumeBar(cylinder, gasUsedL),
    });
  };

  record(0, 0);
  for (const segment of segments) {
    if (segment.phase === 'ascent' && pressureAtAscentBar === null) {
      pressureAtAscentBar = input.startPressureBar - pressureForVolumeBar(cylinder, gasUsedL);
    }
    const steps = Math.max(1, Math.ceil(segment.durationMin / SAMPLE_INTERVAL_MIN - 1e-9));
    const stepMin = segment.durationMin / steps;
    for (let i = 1; i <= steps; i++) {
      const from = depthAt(segment, (i - 1) * stepMin);
      const to = depthAt(segment, i * stepMin);
      tissues = loadTissues(tissues, {
        startPressureBar: depthToPressure(from, env),
        endPressureBar: depthToPressure(to, env),
        durationMin: stepMin,
        gas,
      });
      gasUsedL += gasForStep(segment.phase, from, to, stepMin, breathing, env);
      record(segment.startTimeMin + i * stepMin, to);
    }
  }

  const last = segments.at(-1);
  const runtimeMin = last ? last.startTimeMin + last.durationMin : 0;
  const minimumGasL = minimumGas(input, segments);
  const minimumGasBar = pressureForVolumeBar(cylinder, minimumGasL);
  const endPressureBar = input.startPressureBar - pressureForVolumeBar(cylinder, gasUsedL);
  const maxBottomTimeMin = limit.minutes;
  const withinNoDecoLimit = input.bottomTimeMin <= maxBottomTimeMin;
  const decompressionRequired = !withinNoDecoLimit || maxCeilingBar > surface + 1e-9;
  const bottomPpO2 = ppO2(gas, depthToPressure(depthM, env));

  const plan: Omit<NoDecoPlan, 'warnings'> = {
    input,
    segments,
    samples,
    runtimeMin,
    maxBottomTimeMin,
    leadingCompartment: limit.leadingCompartment === null ? null : limit.leadingCompartment + 1,
    withinNoDecoLimit,
    decompressionRequired,
    maxSurfacingGf,
    bottomPpO2,
    gas: {
      usedL: gasUsedL,
      pressureAtAscentBar: pressureAtAscentBar ?? endPressureBar,
      endPressureBar,
      minimumGasL,
      minimumGasBar,
    },
  };
  return { ...plan, warnings: collectWarnings(plan) };
}

function buildSegments(input: NoDecoPlanInput): PlanSegment[] {
  const { depthM, bottomTimeMin, descentRateMPerMin, ascentRateMPerMin, safetyStop } = input;
  const segments: PlanSegment[] = [];
  let time = 0;
  const add = (phase: Phase, durationMin: number, startDepthM: number, endDepthM: number) => {
    if (durationMin <= 0) return;
    segments.push({
      phase,
      startTimeMin: time,
      durationMin,
      startDepthM,
      endDepthM,
      gasUsedL: gasForStep(
        phase,
        startDepthM,
        endDepthM,
        durationMin,
        input.breathing,
        input.environment,
      ),
    });
    time += durationMin;
  };

  const descentMin = depthM / descentRateMPerMin;
  add('descent', descentMin, 0, depthM);
  add('bottom', bottomTimeMin - descentMin, depthM, depthM);
  if (safetyStop && depthM > safetyStop.depthM) {
    add('ascent', (depthM - safetyStop.depthM) / ascentRateMPerMin, depthM, safetyStop.depthM);
    add('safety-stop', safetyStop.durationMin, safetyStop.depthM, safetyStop.depthM);
    add('ascent', safetyStop.depthM / ascentRateMPerMin, safetyStop.depthM, 0);
  } else {
    add('ascent', depthM / ascentRateMPerMin, depthM, 0);
  }
  return segments;
}

function depthAt(segment: PlanSegment, elapsedMin: number): number {
  const fraction = segment.durationMin === 0 ? 1 : elapsedMin / segment.durationMin;
  return segment.startDepthM + (segment.endDepthM - segment.startDepthM) * fraction;
}

/** Free gas breathed over a stretch with a linear depth change. */
function gasForStep(
  phase: Phase,
  fromDepthM: number,
  toDepthM: number,
  durationMin: number,
  breathing: BreathingRates,
  env: Environment,
): number {
  const rate = phase === 'safety-stop' ? breathing.relaxedLpm : breathing.workingLpm;
  const averagePressure = (depthToPressure(fromDepthM, env) + depthToPressure(toDepthM, env)) / 2;
  return rate * averagePressure * durationMin;
}

/**
 * Rock bottom: the whole team breathing at the stressed rate while solving the
 * problem at depth, then making the planned ascent and safety stop.
 */
function minimumGas(input: NoDecoPlanInput, segments: readonly PlanSegment[]): number {
  const { reserve, breathing, environment: env, depthM } = input;
  const stressedTeamLpm = breathing.workingLpm * reserve.stressFactor * reserve.teamSize;
  const firstAscent = segments.findIndex((s) => s.phase === 'ascent');
  const ascentPressureMin = segments
    .slice(firstAscent)
    .reduce(
      (sum, s) =>
        sum +
        ((depthToPressure(s.startDepthM, env) + depthToPressure(s.endDepthM, env)) / 2) *
          s.durationMin,
      0,
    );
  const problemPressureMin = depthToPressure(depthM, env) * reserve.problemSolvingMin;
  return stressedTeamLpm * (problemPressureMin + ascentPressureMin);
}

function collectWarnings(plan: Omit<NoDecoPlan, 'warnings'>): PlanWarning[] {
  const { input } = plan;
  const warnings: PlanWarning[] = [];
  const add = (code: WarningCode, severity: Severity, values: Record<string, number> = {}) =>
    warnings.push({ code, severity, values });

  if (!plan.withinNoDecoLimit) {
    add('beyond-no-deco-limit', 'danger', {
      bottomTimeMin: input.bottomTimeMin,
      maxBottomTimeMin: plan.maxBottomTimeMin,
    });
  } else if (plan.decompressionRequired) {
    add('ceiling-during-ascent', 'danger');
  }

  if (plan.bottomPpO2 > PPO2_CRITICAL) {
    add('ppo2-critical', 'danger', { ppO2: plan.bottomPpO2, limit: PPO2_CRITICAL });
  } else if (plan.bottomPpO2 > input.maxPpO2 + 1e-9) {
    add('ppo2-above-limit', 'danger', { ppO2: plan.bottomPpO2, limit: input.maxPpO2 });
  }

  if (input.gas.fHe === 0 && input.depthM > RECREATIONAL_AIR_DEPTH_LIMIT_M) {
    add('deeper-than-recreational-air-limit', 'warning', {
      depthM: input.depthM,
      limitM: RECREATIONAL_AIR_DEPTH_LIMIT_M,
    });
  }
  const endM = equivalentNarcoticDepth(input.gas, input.depthM, input.environment);
  if (endM > NARCOSIS_END_M) {
    add('narcosis', 'info', { endM, thresholdM: NARCOSIS_END_M });
  }

  if (plan.gas.endPressureBar < 0) {
    add('out-of-gas', 'danger', { shortfallBar: -plan.gas.endPressureBar });
  } else if (plan.gas.pressureAtAscentBar < plan.gas.minimumGasBar) {
    add('reserve-breached', 'danger', {
      pressureAtAscentBar: plan.gas.pressureAtAscentBar,
      minimumGasBar: plan.gas.minimumGasBar,
    });
  }

  for (const rate of [input.breathing.workingLpm, input.breathing.relaxedLpm]) {
    if (rate < BREATHING_RATE_RANGE_LPM.min || rate > BREATHING_RATE_RANGE_LPM.max) {
      add('breathing-rate-unusual', 'warning', {
        rateLpm: rate,
        minLpm: BREATHING_RATE_RANGE_LPM.min,
        maxLpm: BREATHING_RATE_RANGE_LPM.max,
      });
      break;
    }
  }

  if (input.ascentRateMPerMin > MAX_RECOMMENDED_ASCENT_M_PER_MIN) {
    add('fast-ascent', 'warning', {
      rateMPerMin: input.ascentRateMPerMin,
      limitMPerMin: MAX_RECOMMENDED_ASCENT_M_PER_MIN,
    });
  }
  return warnings;
}

function assertValidInput(input: NoDecoPlanInput): void {
  validateGas(input.gas);
  const problems: string[] = [];
  const check = (ok: boolean, message: string) => {
    if (!ok) problems.push(message);
  };
  const positive = (value: number) => Number.isFinite(value) && value > 0;

  check(positive(input.depthM) && input.depthM <= 200, 'depth must be between 0 and 200 m');
  check(positive(input.descentRateMPerMin), 'descent rate must be positive');
  check(positive(input.ascentRateMPerMin), 'ascent rate must be positive');
  check(
    Number.isFinite(input.bottomTimeMin) &&
      input.bottomTimeMin >= input.depthM / input.descentRateMPerMin,
    'bottom time must include at least the descent',
  );
  check(input.bottomTimeMin <= 24 * 60, 'bottom time must be under 24 hours');
  check(positive(input.cylinder.waterVolumeL), 'cylinder volume must be positive');
  check(positive(input.startPressureBar), 'start pressure must be positive');
  check(positive(input.breathing.workingLpm), 'working breathing rate must be positive');
  check(positive(input.breathing.relaxedLpm), 'relaxed breathing rate must be positive');
  const { low, high } = input.gradientFactors;
  check(
    low > 0 && high > 0 && low <= high && high <= 1,
    'gradient factors must satisfy 0 < low ≤ high ≤ 1',
  );
  check(positive(input.reserve.stressFactor), 'stress factor must be positive');
  check(
    Number.isInteger(input.reserve.teamSize) && input.reserve.teamSize >= 1,
    'team size must be a whole number ≥ 1',
  );
  check(input.reserve.problemSolvingMin >= 0, 'problem-solving time cannot be negative');
  check(positive(input.maxPpO2), 'maximum ppO₂ must be positive');
  if (input.safetyStop) {
    check(input.safetyStop.depthM > 0, 'safety stop depth must be positive');
    check(input.safetyStop.durationMin >= 0, 'safety stop duration cannot be negative');
  }

  if (problems.length > 0) throw new RangeError(`Invalid dive plan: ${problems.join('; ')}`);
}

/** Free gas in the cylinder at the start of the dive. */
export function startingGasL(
  input: Pick<NoDecoPlanInput, 'cylinder' | 'startPressureBar'>,
): number {
  return gasVolumeL(input.cylinder, input.startPressureBar);
}
