import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import ProjectHeaderActions from './ProjectHeaderActions.svelte';

it('opens the Project page from settings and the tools drawer from tools', async () => {
  const onopenproject = vi.fn();
  const ontools = vi.fn();
  render(ProjectHeaderActions, { onopenproject, ontools });
  await fireEvent.click(screen.getByRole('button', { name: 'Project settings' }));
  expect(onopenproject).toHaveBeenCalledTimes(1);
  await fireEvent.click(screen.getByRole('button', { name: 'Project tools' }));
  expect(ontools).toHaveBeenCalledTimes(1);
});
