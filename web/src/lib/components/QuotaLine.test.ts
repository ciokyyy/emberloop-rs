import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import { quotaProvider } from '$lib/models';
import QuotaLine from './QuotaLine.svelte';

const view = (windows: { label: string; usedPercent: number; resetsAt: string | null }[]) => ({
  windows, balance: null, error: null
});
const five = { label: '5-hour', usedPercent: 42, resetsAt: null };
const week = { label: 'Weekly', usedPercent: 7, resetsAt: null };

afterEach(() => vi.restoreAllMocks());

it('maps a model to the provider whose quota it spends', () => {
  const model = (source: string, provider: string) => ({ source, provider }) as never;
  expect(quotaProvider(model('claude', 'anthropic'))).toBe('claude');
  expect(quotaProvider(model('agy', 'google'))).toBe('agy');
  expect(quotaProvider(model('pi', 'openai-codex'))).toBe('openai-codex');
  expect(quotaProvider(model('pi', 'openrouter'))).toBeNull();
  expect(quotaProvider(null)).toBeNull();
});

it('shows the 5-hour window first and a click steps to the next window', async () => {
  vi.spyOn(api, 'providerUsage').mockResolvedValue(view([week, five]));
  render(QuotaLine, { provider: 'claude' });
  expect(await screen.findByText('42%')).toBeTruthy();
  expect(screen.getByText('5-hour')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button'));
  expect(screen.getByText('Weekly')).toBeTruthy();
  expect(screen.getByText('7%')).toBeTruthy();
});

it('draws nothing without a provider, a window or a readable answer', async () => {
  const usage = vi.spyOn(api, 'providerUsage').mockResolvedValue(view([]));
  const none = render(QuotaLine, { provider: null });
  expect(usage).not.toHaveBeenCalled();
  none.unmount();
  const empty = render(QuotaLine, { provider: 'claude' });
  await waitFor(() => expect(usage).toHaveBeenCalled());
  expect(empty.queryByRole('button')).toBeNull();
  usage.mockRejectedValue(new Error('down'));
  await empty.rerender({ provider: 'agy' });
  await waitFor(() => expect(usage).toHaveBeenCalledWith('agy'));
  expect(empty.queryByRole('button')).toBeNull();
});

it('reads again when a turn ends, not while it runs', async () => {
  const usage = vi.spyOn(api, 'providerUsage').mockResolvedValue(view([five]));
  const line = render(QuotaLine, { provider: 'claude', working: true });
  expect(usage).not.toHaveBeenCalled();
  await line.rerender({ working: false });
  await waitFor(() => expect(usage).toHaveBeenCalledTimes(1));
  await line.rerender({ working: true });
  await line.rerender({ working: false });
  await waitFor(() => expect(usage).toHaveBeenCalledTimes(2));
});
