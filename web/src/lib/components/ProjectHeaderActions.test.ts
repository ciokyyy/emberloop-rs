import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import ProjectHeaderActions from './ProjectHeaderActions.svelte';

it('opens the Project page and has no right-hand tools rail button', async () => {
  const onopenproject = vi.fn();
  render(ProjectHeaderActions, { onopenproject });
  await fireEvent.click(screen.getByRole('button', { name: 'Project settings' }));
  expect(onopenproject).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole('button', { name: 'Project tools' })).toBeNull();
});
