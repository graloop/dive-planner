# Dive Planner

A web dive planner that replaces paper tables: enter the dive and your own breathing rate, and see the no-decompression limit, the profile, the gas you will use and the reserve you need, in metric or imperial units.

> **Safety notice.** This is a planning aid for trained divers. It is not a dive computer and not a substitute for training. Decompression models carry risk even when followed exactly. Always dive within your training and follow your dive computer. Provided under the MIT licence, without warranty.

## Status

Phase 1, air and nitrox no-decompression diving, is in progress.

| Phase | Scope                                                                               | Status      |
| ----- | ----------------------------------------------------------------------------------- | ----------- |
| 1     | Air and nitrox no-deco: NDL, gas use, minimum gas, safety stop, units, validation   | In progress |
| 2     | Nitrox decompression: stops with gradient factors, multiple deco gases, CNS and OTU | Planned     |
| 3     | Trimix decompression: helium, END, gas density, lost-gas and bailout plans          | Planned     |

## Features

- **Bühlmann ZH-L16C with gradient factors**, the model most technical dive computers use.
- **No-decompression limit** for any depth, gas, water type and altitude, plus a full table for the gas you chose.
- **Gas planning** from your own working and relaxed breathing rates (SAC): gas used per phase, pressure at the start of the ascent, and minimum gas to bring yourself and a buddy up.
- **Warnings in plain language**: past the limit, ppO₂, narcosis, reserve, out of gas, unusual breathing rates, fast ascents.
- **Interactive profile**: hover any moment to read depth, ceiling, ppO₂ and cylinder pressure.
- **Any units**: metres or feet, bar or psi, litres or cubic feet, °C or °F, mixed as you like. The engine always works in SI units, so switching never changes the maths.
- **Printable slate**, offline use (installable PWA), light and dark themes.

## How it is validated

The engine is checked on every change against published tables and an independent implementation of the same model. The full side-by-side report is in [docs/validation.md](docs/validation.md), and the app shows it live on its Validation page.

| Source                                                           | Model                   | What is checked                                                    |
| ---------------------------------------------------------------- | ----------------------- | ------------------------------------------------------------------ |
| [Dugong `scuba-physics`](https://github.com/jirkapok/GasPlanner) | Bühlmann ZH-L16C (same) | 39 limits in salt and fresh water, GF 100 and 85: **exact match**  |
| U.S. Navy Diving Manual Rev 7, Table 9-7                         | Thalmann VVal-18        | We are more conservative from 45 to 140 fsw; same "unlimited" zone |
| U.S. Navy 1973 limits (46 CFR 197)                               | Haldanian               | We are more conservative at every depth from 40 to 130 fsw         |
| Huggins (1992), six tables at 100 fsw                            | Several                 | Our limit falls inside the published spread                        |
| PADI Recreational Dive Planner                                   | DSAT                    | We are more conservative at the default GF 85                      |

The test suite also covers unit tests against hand-worked and numerical results, property tests (deeper never gives a longer limit, a lower GF never gives a longer limit, and so on), and golden values that force a review of any change in engine output.

## Development

Requires Node.js 22.12 or later (see `.nvmrc`).

```sh
npm install
npm run dev                 # start the app at http://localhost:5173
npm test                    # unit, property, validation and component tests
npm run validate            # validation suite only
npm run validation-report   # regenerate docs/validation.md
npm run check               # format, lint, typecheck and tests, as CI runs them
npm run e2e                 # end-to-end tests in Chromium (desktop and phone)
```

## Project layout

```
packages/units    Unit conversions, display preferences, conservative rounding
packages/engine   Decompression and gas engine (SI units, no UI code)
  src/            Environment, gases, ZH-L16C tissues, NDL, plan builder
  validation/     Published reference data, comparisons, report generator
apps/web          React + Vite web app (Plan, Validation, Settings)
docs/             Validation report
```

## Licence

[MIT](LICENSE).
