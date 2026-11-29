import { useEffect, useState } from 'react';
import { PlanPage } from './components/PlanPage.tsx';
import { SettingsPage } from './components/SettingsPage.tsx';
import { ValidationPage } from './components/ValidationPage.tsx';
import { DEFAULT_DIVE, type DiveInput } from './dive.ts';
import { loadSettings, saveSettings, type Settings } from './settings.ts';

const PAGES = [
  { id: 'plan', label: 'Plan' },
  { id: 'validation', label: 'Validation' },
  { id: 'settings', label: 'Settings' },
] as const;
type PageId = (typeof PAGES)[number]['id'];

function pageFromHash(): PageId {
  const hash = window.location.hash.replace('#', '');
  return PAGES.find((p) => p.id === hash)?.id ?? 'plan';
}

export function App() {
  const [page, setPage] = useState<PageId>(pageFromHash);
  const [settings, setSettings] = useState<Settings>(loadSettings);
  const [dive, setDive] = useState<DiveInput>(DEFAULT_DIVE);

  useEffect(() => {
    const onHash = () => setPage(pageFromHash());
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, []);

  const updateSettings = (next: Settings) => {
    setSettings(next);
    saveSettings(next);
  };

  return (
    <div className="app">
      <header className="topbar">
        <a className="brand" href="#plan">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M3 5h4l3 9h6l2-5h3"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
          Dive Planner
        </a>
        <nav aria-label="Main">
          {PAGES.map((p) => (
            <a key={p.id} href={`#${p.id}`} aria-current={page === p.id ? 'page' : undefined}>
              {p.label}
            </a>
          ))}
        </nav>
      </header>

      <main>
        {page === 'plan' && <PlanPage dive={dive} onDiveChange={setDive} settings={settings} />}
        {page === 'validation' && <ValidationPage units={settings.units} />}
        {page === 'settings' && <SettingsPage settings={settings} onChange={updateSettings} />}
      </main>

      <footer className="disclaimer">
        For trained divers, as a planning aid only. Your dive computer and your training govern the
        dive. Decompression models carry risk even when followed exactly. Open source, MIT licence,
        no warranty.
      </footer>
    </div>
  );
}
