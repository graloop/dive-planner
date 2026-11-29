import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from './App.tsx';

beforeEach(() => {
  localStorage.clear();
  window.location.hash = '';
});
afterEach(cleanup);

const stat = (label: string) => screen.getByText(label).closest('.stat') as HTMLElement;

describe('planning', () => {
  it('plans the default dive within the no-deco limit', () => {
    render(<App />);
    expect(within(stat('No-deco limit')).getByText(/min to spare/)).toBeInTheDocument();
    expect(
      screen.getByText('Within the no-decompression limit, with enough gas.'),
    ).toBeInTheDocument();
  });

  it('warns when the bottom time passes the limit', async () => {
    const user = userEvent.setup();
    render(<App />);
    const bottomTime = screen.getByLabelText('Bottom time');
    await user.clear(bottomTime);
    await user.type(bottomTime, '90');
    expect(screen.getByText(/past the no-decompression limit/)).toBeInTheDocument();
    expect(within(stat('No-deco limit')).getByText('exceeded')).toBeInTheDocument();
  });

  it('keeps the last valid value while the diver is typing', async () => {
    const user = userEvent.setup();
    render(<App />);
    const depth = screen.getByLabelText('Depth');
    await user.clear(depth);
    expect(depth).toHaveAttribute('aria-invalid', 'true');
    expect(within(stat('No-deco limit')).getByText(/min to spare/)).toBeInTheDocument();
  });
});

describe('units', () => {
  it('switches the whole app to imperial', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole('link', { name: 'Settings' }));
    await user.click(screen.getByRole('radio', { name: 'Imperial' }));
    await user.click(screen.getByRole('link', { name: 'Plan' }));

    // 18 m shows as 59 ft; pressures in psi.
    expect(screen.getByLabelText('Depth')).toHaveValue(59);
    expect(within(stat('Gas at ascent')).getByText(/^\d+ psi$/)).toBeInTheDocument();
    expect(within(stat('Gas at ascent')).getByText(/^minimum \d+ psi$/)).toBeInTheDocument();
    expect(screen.getByText('No-deco limits on Air')).toBeInTheDocument();
    expect(screen.getAllByText(/ft$/).length).toBeGreaterThan(0);
  });

  it('remembers settings between visits', async () => {
    const user = userEvent.setup();
    const { unmount } = render(<App />);
    await user.click(screen.getByRole('link', { name: 'Settings' }));
    await user.selectOptions(screen.getByLabelText('Pressure'), 'psi');
    unmount();

    render(<App />);
    expect(screen.getByLabelText('Pressure')).toHaveValue('psi');
  });
});

describe('validation page', () => {
  it('shows every same-model limit matching', async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole('link', { name: 'Validation' }));
    expect(screen.getByText(/39 of 39 limits match exactly/)).toBeInTheDocument();
    expect(screen.queryByText('NO')).not.toBeInTheDocument();
  });
});
