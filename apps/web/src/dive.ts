import {
  CYLINDER_PRESETS,
  createEnvironment,
  nitrox,
  type Cylinder,
  type NoDecoPlanInput,
} from '@dive-planner/engine';
import type { Settings } from './settings.ts';

/** What the diver fills in for one dive. SI units, like the engine. */
export interface DiveInput {
  readonly depthM: number;
  readonly bottomTimeMin: number;
  readonly o2Percent: number;
  /** Index into CYLINDER_PRESETS, or -1 for a custom cylinder. */
  readonly cylinderPreset: number;
  readonly customCylinder: Cylinder;
  readonly startPressureBar: number;
  readonly workingSacLpm: number;
  readonly relaxedSacLpm: number;
}

export const DEFAULT_DIVE: DiveInput = {
  depthM: 18,
  bottomTimeMin: 35,
  o2Percent: 21,
  cylinderPreset: 1,
  customCylinder: { name: 'Custom', waterVolumeL: 12, workingPressureBar: 232 },
  startPressureBar: 200,
  workingSacLpm: 15,
  relaxedSacLpm: 12,
};

export function cylinderOf(dive: DiveInput): Cylinder {
  return CYLINDER_PRESETS[dive.cylinderPreset] ?? dive.customCylinder;
}

export function toPlanInput(dive: DiveInput, settings: Settings): NoDecoPlanInput {
  return {
    depthM: dive.depthM,
    bottomTimeMin: dive.bottomTimeMin,
    gas: nitrox(dive.o2Percent),
    cylinder: cylinderOf(dive),
    startPressureBar: dive.startPressureBar,
    breathing: { workingLpm: dive.workingSacLpm, relaxedLpm: dive.relaxedSacLpm },
    environment: createEnvironment({
      altitudeM: settings.altitudeM,
      waterType: settings.waterType,
    }),
    gradientFactors: { low: settings.gfLow, high: settings.gfHigh },
    descentRateMPerMin: settings.descentRateMPerMin,
    ascentRateMPerMin: settings.ascentRateMPerMin,
    safetyStop: settings.safetyStop
      ? { depthM: settings.safetyStopDepthM, durationMin: settings.safetyStopMin }
      : null,
    reserve: {
      stressFactor: settings.stressFactor,
      teamSize: settings.teamSize,
      problemSolvingMin: settings.problemSolvingMin,
    },
    maxPpO2: settings.maxPpO2,
  };
}
